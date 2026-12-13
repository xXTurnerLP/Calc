//! The programmer panel: every base at once, word size and signedness, and a clickable,
//! draggable bit grid (R-20..R-24).

use super::App;
use super::widgets::{ACCENT, DIM, WARN, mono};
use crate::engine::{Fit, Float, Value, Width, Word, group, unix_time};
use eframe::egui::{self, RichText, Sense, Stroke};

pub const WORD_SIZES: [u32; 4] = [8, 16, 32, 64];
const BIT_W: f32 = 15.0;
const BIT_H: f32 = 22.0;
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

    /// Literal text for a base, the way it's copied: it always parses back as the same number.
    fn literal(&self, w: &Word, base: Base) -> String {
        match base {
            Base::Hex => format!("0x{:X}", w.unsigned()),
            Base::Dec if self.settings.signed => w.signed().to_string(),
            Base::Dec => w.unsigned().to_string(),
            Base::Oct => format!("0o{:o}", w.unsigned()),
            Base::Bin => format!("0b{:b}", w.unsigned()),
        }
    }

    pub(super) fn copy_base(&mut self, ctx: &egui::Context, base: Base) {
        let w = self.word();
        let text = self.literal(&w, base);
        self.copy(ctx, &text, base.name());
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
                let label = RichText::new(bits.to_string()).font(mono(13.0));
                let key = WORD_SIZES.iter().position(|&b| b == bits).unwrap() + 1;
                let button = egui::Button::new(label).selected(self.settings.word_bits == bits);
                if ui
                    .add(button)
                    .on_hover_text(format!("{bits}-bit (Alt+{key})"))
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
            let button = egui::Button::new(RichText::new(sign).font(mono(13.0)));
            if ui
                .add(button)
                .on_hover_text("Signed / unsigned (Alt+S)")
                .clicked()
            {
                self.toggle_signed();
            }
            let button = egui::Button::new(RichText::new("wrap").font(mono(13.0)))
                .selected(self.settings.wrap);
            if ui
                .add(button)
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
        for base in [Base::Hex, Base::Dec, Base::Oct, Base::Bin] {
            if self.base_row(ui, &w, base) {
                self.copy_base(&ctx, base);
            }
        }
        self.hints(ui);
        ui.add_space(6.0);
        if let Some(raw) = self.bit_grid(ui, &w) {
            self.set_bits(raw);
        }
        ui.add_space(6.0);
        self.float_section(ui);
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
                ui.add_space(40.0);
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
                    Stroke::new(1.0, DIM),
                    egui::StrokeKind::Outside,
                );
                let alpha = alpha.map(|a| format!("  A {a}")).unwrap_or_default();
                ui.label(
                    RichText::new(format!("R {r}  G {g}  B {b}{alpha}"))
                        .font(mono(12.0))
                        .color(DIM),
                );
            });
        }
        if let Some(time) = self.panel_value().and_then(unix_time) {
            ui.horizontal(|ui| {
                ui.add_space(40.0);
                ui.label(
                    RichText::new(format!("≈ {time}"))
                        .font(mono(12.0))
                        .color(DIM),
                )
                .on_hover_text("The value read as a unix timestamp");
            });
        }
    }

    /// The value as f64/f32, or the integer's bits read as one (R-28).
    fn float_section(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add_sized(
                [36.0, 18.0],
                egui::Label::new(RichText::new("FLOAT").font(mono(12.0)).color(DIM)),
            );
            for (bits, label, hover) in [
                (false, "value", "The value stored as a float"),
                (
                    true,
                    "bits",
                    "The value's bits read as a float (0x3F800000 → 1 as f32)",
                ),
            ] {
                let button = egui::Button::new(RichText::new(label).font(mono(12.0)))
                    .selected(self.float_bits == bits);
                if ui.add(button).on_hover_text(hover).clicked() {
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

    /// One "HEX  FFFF 0000" row. Returns true when clicked (copy).
    fn base_row(&self, ui: &mut egui::Ui, w: &Word, base: Base) -> bool {
        let digits_per_word = |per_digit: u32| w.bits.div_ceil(per_digit) as usize;
        let text = match base {
            Base::Hex => group(
                &format!("{:0width$X}", w.unsigned(), width = digits_per_word(4)),
                4,
                ' ',
            ),
            Base::Dec => {
                let main = if self.settings.signed {
                    w.signed().to_string()
                } else {
                    w.unsigned().to_string()
                };
                let (sign, digits) = main.split_at(usize::from(main.starts_with('-')));
                format!("{sign}{}", group(digits, 3, ','))
            }
            Base::Oct => group(&format!("{:o}", w.unsigned()), 3, ' '),
            Base::Bin => group(
                &format!("{:0width$b}", w.unsigned(), width = w.bits as usize),
                4,
                ' ',
            ),
        };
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

        let response = copy_row(ui, |ui| {
            ui.add_sized(
                [36.0, 18.0],
                egui::Label::new(
                    RichText::new(base.name().to_uppercase())
                        .font(mono(12.0))
                        .color(DIM),
                ),
            );
            ui.add(
                egui::Label::new(RichText::new(&text).font(mono(15.0)))
                    .wrap()
                    .selectable(false),
            );
            if let Some(other) = other {
                ui.label(RichText::new(other).font(mono(12.0)).color(DIM));
            }
        });
        let shortcut = base.name().chars().next().unwrap().to_ascii_uppercase();
        response
            .on_hover_text(format!(
                "Click to copy as {} (Ctrl+Shift+{shortcut})",
                self.literal(w, base)
            ))
            .clicked()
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
                egui::vec2(per_line_width(per_line), BIT_H + 12.0),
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
                let color = if on { ACCENT } else { DIM };
                painter.text(
                    bit_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    if on { "1" } else { "0" },
                    mono(13.0),
                    color,
                );
                if i.is_multiple_of(4) {
                    painter.text(
                        egui::pos2(bit_rect.right(), bit_rect.bottom() + 1.0),
                        egui::Align2::RIGHT_TOP,
                        i.to_string(),
                        mono(9.0),
                        DIM,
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
    let response = copy_row(ui, |ui| {
        ui.add_sized(
            [36.0, 18.0],
            egui::Label::new(RichText::new(name(f.width)).font(mono(12.0)).color(DIM)),
        );
        ui.label(RichText::new(group(&f.hex(), 4, ' ')).font(mono(15.0)));
        ui.add_space(8.0);
        let color = if f.fit == Fit::Overflow {
            WARN
        } else {
            ui.visuals().text_color()
        };
        ui.add(
            egui::Label::new(RichText::new(&f.short).font(mono(15.0)).color(color))
                .truncate()
                .selectable(false),
        );
        if !tags.is_empty() {
            ui.label(RichText::new(tags.join(" ")).font(mono(12.0)).color(DIM));
        }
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

fn name(width: Width) -> &'static str {
    match width {
        Width::F32 => "f32",
        Width::F64 => "f64",
    }
}

/// A clickable row that outlines itself on hover, like the base rows.
fn copy_row(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui)) -> egui::Response {
    // Wrapped, so a 64-bit BIN row breaks between nibble groups in a narrow window.
    let response = ui
        .horizontal_wrapped(contents)
        .response
        .interact(Sense::click());
    if response.hovered() {
        ui.painter().rect_stroke(
            response.rect.expand(1.0),
            3.0,
            Stroke::new(1.0, ui.visuals().widgets.hovered.bg_stroke.color),
            egui::StrokeKind::Outside,
        );
    }
    response
}

#[derive(Clone, Copy)]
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
}

/// `0xRRGGBB` / `#RRGGBB` as RGB, plus alpha for `0xRRGGBBAA`. Only a lone literal with exactly 6
/// or 8 hex digits counts, so ordinary numbers don't grow a colour swatch.
fn colour_literal(src: &str) -> Option<([u8; 3], Option<u8>)> {
    let src = src.trim();
    let digits = ["0x", "0X", "#"].iter().find_map(|p| src.strip_prefix(p))?;
    if !matches!(digits.len(), 6 | 8) || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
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
            "#12",
            "16746496",
            "0xGG8800",
            "",
        ] {
            assert_eq!(colour_literal(src), None, "{src}");
        }
    }
}
