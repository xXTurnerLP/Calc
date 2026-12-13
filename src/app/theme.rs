//! Design tokens and the egui style built from them. docs/DESIGN.md explains the rules; every
//! colour, text size and gap in the UI comes from here.

use eframe::egui::{self, Color32, CornerRadius, Frame, Margin, RichText, Stroke, Vec2};

// Surfaces, darkest to lightest: lighter means higher. Contrast ratios against them are in
// docs/DESIGN.md; primary and secondary text are >= 7:1 on all of them.
pub const BG_BASE: Color32 = Color32::from_rgb(0x13, 0x14, 0x17);
pub const BG_MAIN: Color32 = Color32::from_rgb(0x18, 0x19, 0x1d);
pub const BG_CARD: Color32 = Color32::from_rgb(0x20, 0x22, 0x27);
pub const CONTROL: Color32 = Color32::from_rgb(0x2a, 0x2d, 0x33);
pub const CONTROL_HOVER: Color32 = Color32::from_rgb(0x34, 0x37, 0x3e);
pub const CONTROL_ACTIVE: Color32 = Color32::from_rgb(0x3e, 0x42, 0x4a);
pub const BORDER: Color32 = Color32::from_rgb(0x2e, 0x31, 0x38);

pub const TEXT: Color32 = Color32::from_rgb(0xe8, 0xea, 0xed);
pub const TEXT_2: Color32 = Color32::from_rgb(0xb0, 0xb5, 0xbe);
/// Labels and metadata only: 4.95:1 on cards, too faint for anything that must be read.
pub const TEXT_3: Color32 = Color32::from_rgb(0x8a, 0x90, 0x9a);

/// Desaturated, so it doesn't vibrate against the dark surfaces.
pub const ACCENT: Color32 = Color32::from_rgb(0x7c, 0xac, 0xf8);
/// Selected chips, selected history rows, text selection.
pub const ACCENT_BG: Color32 = Color32::from_rgb(0x23, 0x3a, 0x5e);
pub const ERROR: Color32 = Color32::from_rgb(0xf2, 0x8b, 0x82);
pub const WARN: Color32 = Color32::from_rgb(0xe6, 0xb8, 0x5c);

// Type scale. Numbers are always monospace.
pub const CAPTION: f32 = 11.0;
pub const SMALL: f32 = 12.0;
pub const BODY: f32 = 13.0;
pub const VALUE: f32 = 15.0;
pub const INPUT: f32 = 18.0;
pub const RESULT: f32 = 30.0;

// Spacing, on a 4 px grid.
pub const XS: f32 = 4.0;
pub const S: f32 = 8.0;
pub const M: f32 = 12.0;

const RADIUS: u8 = 6;
const CARD_RADIUS: u8 = 8;

/// Inter for UI text, JetBrains Mono for numbers and expressions (both OFL, licences in
/// assets/fonts). egui's own fonts stay behind them as fallbacks for symbols Inter's Latin
/// subset lacks (× ÷ √ ← ★).
fn fonts() -> egui::FontDefinitions {
    use egui::{FontData, FontFamily};
    use std::sync::Arc;
    let mut fonts = egui::FontDefinitions::default();
    for (name, data, family) in [
        (
            "inter",
            &include_bytes!("../../assets/fonts/Inter-Regular.ttf")[..],
            FontFamily::Proportional,
        ),
        (
            "jetbrains-mono",
            &include_bytes!("../../assets/fonts/JetBrainsMono-Regular.ttf")[..],
            FontFamily::Monospace,
        ),
    ] {
        fonts
            .font_data
            .insert(name.into(), Arc::new(FontData::from_static(data)));
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(0, name.into());
    }
    fonts
}

pub fn apply(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        let v = &mut style.visuals;
        v.dark_mode = true;
        v.panel_fill = BG_MAIN;
        v.window_fill = BG_CARD;
        v.window_stroke = Stroke::new(1.0, BORDER);
        v.window_corner_radius = CornerRadius::same(10);
        v.menu_corner_radius = CornerRadius::same(CARD_RADIUS);
        // Text fields sit inset: darker than the card around them.
        v.extreme_bg_color = BG_BASE;
        v.text_edit_bg_color = Some(BG_BASE);
        v.faint_bg_color = BG_CARD;
        v.hyperlink_color = ACCENT;
        v.warn_fg_color = WARN;
        v.error_fg_color = ERROR;
        v.selection.bg_fill = ACCENT_BG;
        v.selection.stroke = Stroke::new(1.0, ACCENT);
        // A blinking cursor repaints twice a second forever; a solid one lets an idle window
        // use no CPU at all (N-3).
        v.text_cursor.blink = false;
        v.text_cursor.stroke = Stroke::new(2.0, ACCENT);

        let radius = CornerRadius::same(RADIUS);
        let w = &mut v.widgets;
        // Labels, separators and frames.
        w.noninteractive.bg_fill = BG_MAIN;
        w.noninteractive.weak_bg_fill = BG_MAIN;
        w.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_2);
        w.noninteractive.corner_radius = radius;
        for (state, fill, text) in [
            (&mut w.inactive, CONTROL, TEXT_2),
            // A clear step up on hover: one shade (CONTROL_HOVER) was too faint to notice.
            (&mut w.hovered, CONTROL_ACTIVE, TEXT),
            (&mut w.active, CONTROL_ACTIVE, TEXT),
            (&mut w.open, CONTROL_HOVER, TEXT),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            // Borders only where they carry meaning (the focused text field, via selection).
            state.bg_stroke = Stroke::new(1.0, BORDER);
            state.fg_stroke = Stroke::new(1.0, text);
            state.corner_radius = radius;
            state.expansion = 0.0;
        }
        w.inactive.bg_stroke = Stroke::NONE;
        w.hovered.bg_stroke = Stroke::NONE;
        // egui draws a keyboard-focused widget as `active`: the accent ring is how Tab
        // navigation shows where it is.
        w.active.bg_stroke = Stroke::new(1.0, ACCENT);
        v.interact_cursor = Some(egui::CursorIcon::PointingHand);

        let s = &mut style.spacing;
        s.item_spacing = Vec2::new(S, 6.0);
        s.button_padding = Vec2::new(S, 3.0);
        s.interact_size.y = 22.0;
        s.window_margin = Margin::same(M as i8);
        s.menu_margin = Margin::same(6);
    });
}

/// A group on the central column: related things share a surface, groups are apart.
pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    Frame::NONE
        .fill(BG_CARD)
        .corner_radius(CORNER_CARD)
        .inner_margin(Margin::same(M as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // The column spaces cards apart; inside a card, items sit at the normal spacing.
            ui.spacing_mut().item_spacing = ui.ctx().global_style().spacing.item_spacing;
            add(ui)
        })
        .inner
}

const CORNER_CARD: CornerRadius = CornerRadius::same(CARD_RADIUS);

/// A side panel's frame: the darkest surface, so the centre reads as the work area.
pub fn side_frame() -> Frame {
    Frame::NONE
        .fill(BG_BASE)
        .inner_margin(Margin::same(M as i8))
}

pub fn central_frame() -> Frame {
    Frame::NONE
        .fill(BG_MAIN)
        .inner_margin(Margin::same(M as i8))
}

/// A toggle in a header row. Selected chips take the accent (via `selection`).
pub fn chip(ui: &mut egui::Ui, text: &str, selected: bool) -> egui::Response {
    let label = RichText::new(text).size(SMALL);
    ui.add(egui::Button::new(label).selected(selected))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: Color32) -> f64 {
        let ch = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f64 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// The contrast rules in docs/DESIGN.md, so a tweak to a colour can't quietly break them.
    #[test]
    fn text_contrast() {
        for surface in [BG_BASE, BG_MAIN, BG_CARD] {
            assert!(contrast(TEXT, surface) >= 7.0);
            assert!(contrast(TEXT_2, surface) >= 7.0);
            assert!(contrast(TEXT_3, surface) >= 4.5);
            assert!(contrast(ACCENT, surface) >= 4.5);
            assert!(contrast(ERROR, surface) >= 4.5);
            assert!(contrast(WARN, surface) >= 4.5);
        }
        // Button labels.
        assert!(contrast(TEXT_2, CONTROL) >= 4.5);
        assert!(contrast(ACCENT, CONTROL) >= 4.5);
        assert!(contrast(ACCENT, ACCENT_BG) >= 4.5);
    }
}
