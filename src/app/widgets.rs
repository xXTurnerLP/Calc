//! Small drawing helpers and the colour palette shared by the panels.

use crate::engine::Value;
use dashu::integer::UBig;
use eframe::egui::{self, Color32, FontId, RichText};

pub const DIM: Color32 = Color32::from_gray(110);
pub const ACCENT: Color32 = Color32::from_rgb(90, 160, 255);
pub const ERROR: Color32 = Color32::from_rgb(240, 100, 100);
pub const WARN: Color32 = Color32::from_rgb(230, 180, 80);

/// Longer results are shortened on screen; copying always gives the full value.
const MAX_SHOWN_CHARS: usize = 1000;

pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

/// A right-aligned number that shrinks to fit the width (down to a readable minimum), then
/// wraps. Never clipped: a calculator must not hide digits.
pub fn fit_number(ui: &mut egui::Ui, text: &str, size: f32, color: Color32) -> egui::Response {
    const MIN_SIZE: f32 = 14.0;
    let width = ui.available_width();
    let natural = ui
        .fonts_mut(|f| f.layout_no_wrap(text.to_owned(), mono(size), color))
        .size()
        .x;
    let size = if natural > width {
        (size * width / natural).max(MIN_SIZE.min(size))
    } else {
        size
    };
    ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
        let text = RichText::new(text).font(mono(size)).color(color);
        ui.add(egui::Label::new(text).wrap())
    })
    .inner
}

pub fn shorten(s: &str) -> String {
    if s.len() <= MAX_SHOWN_CHARS {
        return s.to_string();
    }
    format!("{}… ({} digits)", &s[..MAX_SHOWN_CHARS], s.len())
}

/// "1/3" for exact non-integers whose decimal form doesn't terminate (0.5 already says it all).
pub fn fraction(v: &Value) -> Option<String> {
    let Value::Exact(r) = v else { return None };
    let mut rest = r.denominator().clone();
    for p in [2u8, 5] {
        while (&rest % p) == 0u8 {
            rest /= p;
        }
    }
    let den = r.denominator().to_string();
    if rest == UBig::ONE || den.len() > 12 {
        return None;
    }
    Some(format!("{}/{den}", r.numerator()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Settings, eval};

    fn frac(src: &str) -> Option<String> {
        fraction(&eval(src, None, &Settings::default()).unwrap())
    }

    #[test]
    fn fraction_only_for_repeating_decimals() {
        assert_eq!(frac("1/3").as_deref(), Some("1/3"));
        assert_eq!(frac("-5/6").as_deref(), Some("-5/6"));
        assert_eq!(frac("1/8"), None, "0.125 terminates");
        assert_eq!(frac("7/20"), None);
        assert_eq!(frac("4"), None);
        assert_eq!(frac("sqrt(2)"), None);
    }
}
