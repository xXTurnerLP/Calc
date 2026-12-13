//! The keypad (R-63): buttons that edit the expression line at its cursor, exactly as typing
//! would. It is never a mode: Enter, typing and clicking can be mixed freely.

use super::App;
use super::theme::*;
use super::widgets::mono;
use eframe::egui::{
    self, Color32, FontId, Sense, TextFormat, Vec2,
    text::{CCursor, CCursorRange, LayoutJob},
};
use std::ops::Range;

/// Width the keypad needs as a side panel: one column of clusters with ~44 px keys.
pub const SIDE_WIDTH: f32 = 200.0;
const KEY_H: f32 = 32.0;
const KEY_MIN_W: f32 = 40.0;
const KEY_MAX_W: f32 = 64.0;
const GAP: f32 = 4.0;
const CLUSTER_GAP: f32 = 12.0;
const COLS: usize = 4;

#[derive(Clone, Copy)]
enum Act {
    Insert(&'static str),
    Backspace,
    Clear,
    Commit,
}

/// Decides the colours, so each cluster reads as a group.
#[derive(Clone, Copy)]
enum Kind {
    Digit,
    Op,
    Func,
    Edit,
}

struct Key {
    /// Text after a `^` is drawn as a superscript: `x^y` shows xʸ, which no bundled font has.
    label: &'static str,
    act: Act,
    kind: Kind,
    /// What the key means, when the label alone doesn't say it.
    tip: &'static str,
}

const fn key(label: &'static str, insert: &'static str, kind: Kind, tip: &'static str) -> Key {
    Key {
        label,
        act: Act::Insert(insert),
        kind,
        tip,
    }
}

const fn digit(d: &'static str) -> Key {
    key(d, d, Kind::Digit, "")
}

const fn op(label: &'static str, insert: &'static str, tip: &'static str) -> Key {
    key(label, insert, Kind::Op, tip)
}

const fn func(label: &'static str, insert: &'static str, tip: &'static str) -> Key {
    key(label, insert, Kind::Func, tip)
}

#[rustfmt::skip]
// Statics, not consts: the layout finds the number pad by address, and each use of a const
// may be a separate copy (in debug builds it is, and the = key went missing).
static NUMBERS: [Key; 20] = [
    Key { label: "CLR", act: Act::Clear, kind: Kind::Edit, tip: "" },
    Key { label: "←", act: Act::Backspace, kind: Kind::Edit, tip: "" },
    op("(", "(", ""), op(")", ")", ""),
    digit("7"), digit("8"), digit("9"), op("÷", "/", "Divide"),
    digit("4"), digit("5"), digit("6"), op("×", "*", "Multiply"),
    digit("1"), digit("2"), digit("3"),
    op("-", "-", "Subtract. On empty input this inserts ans- (typing - starts a negative number)"),
    digit("0"), digit("."), op("%", "%", "Remainder (sign follows the dividend)"), op("+", "+", "Add"),
];

const COMMIT: Key = Key {
    label: "=",
    act: Act::Commit,
    kind: Kind::Edit,
    tip: "",
};

#[rustfmt::skip]
static BITS: [Key; 16] = [
    digit("A"), digit("B"), digit("C"), digit("D"),
    digit("E"), digit("F"), op("0x", "0x", "Hex literal prefix"), op("0b", "0b", "Binary literal prefix"),
    op("&", "&", "Bitwise AND"), op("|", "|", "Bitwise OR"), op("XOR", "^", "Bitwise XOR"), op("~", "~", "Bitwise NOT"),
    op("<<", "<<", "Shift left"), op(">>", ">>", "Shift right (arithmetic)"),
    op("x^y", "**", "Power"), op("!", "!", "Factorial"),
];

#[rustfmt::skip]
static FUNCS: [Key; 12] = [
    func("sin", "sin(", "Sine, in the angle unit shown above"),
    func("cos", "cos(", "Cosine"),
    func("tan", "tan(", "Tangent"),
    func("√", "sqrt(", "Square root"),
    func("ln", "ln(", "Natural logarithm"),
    func("log", "log(", "Base-10 logarithm; log(x, base) for any base"),
    func("exp", "exp(", "e to the power x"),
    func("abs", "abs(", "Absolute value"),
    func("π", "pi", "Pi"),
    func("e", "e", "Euler's number"),
    func("ans", "ans", "The previous result"),
    func(",", ",", "Separates function arguments"),
];

impl App {
    /// Clusters flow into as many columns as fit: one column stacks them (side panel, narrow
    /// window), wider areas put the number pad on the right like a desk calculator.
    pub(super) fn keypad(&mut self, ui: &mut egui::Ui) {
        let avail = ui.available_width();
        let cluster_w = |key_w: f32| COLS as f32 * key_w + (COLS - 1) as f32 * GAP;
        let columns = (1..=3)
            .rev()
            .find(|&n| n as f32 * cluster_w(KEY_MIN_W) + (n - 1) as f32 * CLUSTER_GAP <= avail)
            .unwrap_or(1);
        let per_cluster = (avail - (columns - 1) as f32 * CLUSTER_GAP) / columns as f32;
        let key_w = ((per_cluster - (COLS - 1) as f32 * GAP) / COLS as f32)
            .floor()
            .clamp(KEY_MIN_W, KEY_MAX_W);
        let size = Vec2::new(key_w, KEY_H);

        let layout: &[&[&[Key]]] = match columns {
            1 => &[&[&NUMBERS, &BITS, &FUNCS]],
            2 => &[&[&BITS, &FUNCS], &[&NUMBERS]],
            _ => &[&[&FUNCS], &[&BITS], &[&NUMBERS]],
        };
        let mut pressed = None;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(GAP);
            for (c, column) in layout.iter().enumerate() {
                if c > 0 {
                    // Item spacing already adds GAP on each side of this space.
                    ui.add_space(CLUSTER_GAP - 2.0 * GAP);
                }
                ui.vertical(|ui| {
                    for (i, cluster) in column.iter().enumerate() {
                        if i > 0 {
                            ui.add_space(CLUSTER_GAP - GAP);
                        }
                        for row in cluster.chunks(COLS) {
                            ui.horizontal(|ui| {
                                for k in row {
                                    if key_button(ui, k, size).clicked() {
                                        pressed = Some(k.act);
                                    }
                                }
                            });
                        }
                        // The number pad ends with a full-width =, the one key that commits.
                        if std::ptr::eq(cluster.as_ptr(), NUMBERS.as_ptr()) {
                            let wide = Vec2::new(cluster_w(key_w), KEY_H);
                            if key_button(ui, &COMMIT, wide).clicked() {
                                pressed = Some(COMMIT.act);
                            }
                        }
                    }
                });
            }
        });
        if let Some(act) = pressed {
            self.press(ui.ctx(), act);
        }
    }

    fn press(&mut self, ctx: &egui::Context, act: Act) {
        match act {
            Act::Insert(text) => {
                let text = insert_text(text, &self.input, self.current.is_some());
                self.edit_input(ctx, |input, sel| insert(input, sel, text));
            }
            Act::Backspace => self.edit_input(ctx, backspace),
            Act::Clear => {
                self.recall = None;
                self.set_input(String::new());
            }
            Act::Commit => self.enter(),
        }
        // The expression line may already have been drawn this frame.
        ctx.request_repaint();
    }

    /// Apply an edit at the expression line's cursor (or its end, if it never had one) and
    /// put the cursor after the edit, so typing and clicking mix freely.
    pub(super) fn edit_input(
        &mut self,
        ctx: &egui::Context,
        edit: impl FnOnce(&str, Range<usize>) -> (String, usize),
    ) {
        // The same id input.rs gives the expression TextEdit.
        let id = egui::Id::unique("expression-input");
        let state = egui::TextEdit::load_state(ctx, id);
        let end = self.input.chars().count();
        let sel = state
            .as_ref()
            .and_then(|s| s.cursor.char_range())
            .map(|r| {
                let r = r.as_sorted_char_range();
                r.start.0..r.end.0
            })
            .unwrap_or(end..end);
        let (text, cursor) = edit(&self.input, sel);
        if text != self.input {
            self.recall = None;
            self.set_input(text);
        }
        self.move_cursor_to_end = false;
        if let Some(mut state) = state {
            let cursor = CCursor::new(cursor);
            state.cursor.set_char_range(Some(CCursorRange::one(cursor)));
            state.store(ctx, id);
        }
    }
}

fn key_button(ui: &mut egui::Ui, k: &Key, size: Vec2) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    // Quiet keys: the numbers they produce are what should stand out (docs/DESIGN.md).
    let (fill, color) = match (k.kind, k.act) {
        (_, Act::Commit) => (ACCENT_BG, ACCENT),
        (_, Act::Clear) => (BG_CARD, ERROR),
        (Kind::Digit, _) => (CONTROL, TEXT),
        (Kind::Op, _) => (BG_CARD, ACCENT),
        (Kind::Func | Kind::Edit, _) => (BG_CARD, TEXT_2),
    };
    let fill = if response.is_pointer_button_down_on() {
        fill.lerp_to_gamma(Color32::WHITE, 0.16)
    } else if response.hovered() {
        fill.lerp_to_gamma(Color32::WHITE, 0.08)
    } else {
        fill
    };
    if ui.is_rect_visible(rect) {
        ui.painter().rect_filled(rect, 6.0, fill);
        let galley = ui.painter().layout_job(label_job(k, color));
        let pos = rect.center() - galley.size() / 2.0;
        ui.painter().galley(pos, galley, color);
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let tip = match k.act {
        Act::Insert(text) if k.tip.is_empty() => format!("Type {text}"),
        Act::Insert(text) => format!("{}\nType {text}", k.tip),
        Act::Backspace => "Delete before the cursor (Backspace)".to_string(),
        Act::Clear => "Clear the input (Esc)".to_string(),
        Act::Commit => "Commit to history (Enter)".to_string(),
    };
    response.on_hover_text(tip)
}

/// Monospace like the input. Hack has every symbol used here (√ π × ÷ ←); the bundled
/// proportional font lacks ←, and there is no emoji font to fall back on.
fn font(k: &Key) -> FontId {
    let base = k.label.split('^').next().unwrap_or_default();
    mono(if base.chars().count() > 2 { 14.0 } else { 17.0 })
}

fn label_job(k: &Key, color: Color32) -> LayoutJob {
    let font_id = font(k);
    let (base, sup) = k.label.split_once('^').unwrap_or((k.label, ""));
    let mut job = LayoutJob::default();
    let format = TextFormat {
        font_id: font_id.clone(),
        color,
        ..Default::default()
    };
    job.append(base, 0.0, format.clone());
    job.append(
        sup,
        0.0,
        TextFormat {
            font_id: mono(font_id.size * 0.7),
            valign: egui::Align::TOP,
            ..format
        },
    );
    job
}

/// What a key inserts given the input. − on empty input means "ans minus" when there is an
/// `ans` (R-03), because a keypad user pressing − after = wants to subtract. Typing `-` stays a
/// negative sign; other binary operators chain from `ans` on their own.
fn insert_text(text: &'static str, input: &str, has_ans: bool) -> &'static str {
    if text == "-" && has_ans && input.trim().is_empty() {
        "ans-"
    } else {
        text
    }
}

fn byte_at(s: &str, char_index: usize) -> usize {
    s.char_indices().nth(char_index).map_or(s.len(), |(b, _)| b)
}

/// Replace the selection (char indices) with `text`. Keys ending in `(` wrap a selection instead:
/// `2` selected, then √ gives `sqrt(2)`. Returns the new text and char cursor.
pub(super) fn insert(input: &str, sel: Range<usize>, text: &str) -> (String, usize) {
    let (start, end) = (byte_at(input, sel.start), byte_at(input, sel.end));
    let selected = &input[start..end];
    let new = if text.ends_with('(') && !selected.is_empty() {
        format!("{text}{selected})")
    } else {
        text.to_string()
    };
    let cursor = input[..start].chars().count() + new.chars().count();
    (format!("{}{new}{}", &input[..start], &input[end..]), cursor)
}

/// Delete the selection, or else the char before the cursor.
fn backspace(input: &str, sel: Range<usize>) -> (String, usize) {
    let (mut start, end) = (byte_at(input, sel.start), byte_at(input, sel.end));
    if start == end {
        let Some((b, _)) = input[..start].char_indices().next_back() else {
            return (input.to_string(), 0);
        };
        start = b;
    }
    let cursor = input[..start].chars().count();
    (format!("{}{}", &input[..start], &input[end..]), cursor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_at_cursor_and_over_selection() {
        assert_eq!(insert("", 0..0, "7"), ("7".into(), 1));
        assert_eq!(insert("12", 1..1, "+"), ("1+2".into(), 2));
        assert_eq!(insert("1+2", 1..2, "*"), ("1*2".into(), 2));
        // Char indices, not bytes: π is two bytes.
        assert_eq!(insert("π2", 1..1, "*"), ("π*2".into(), 2));
        // A stale cursor past the end inserts at the end.
        assert_eq!(insert("12", 5..5, "3"), ("123".into(), 3));
    }

    #[test]
    fn function_key_wraps_selection() {
        assert_eq!(insert("1+2", 2..3, "sqrt("), ("1+sqrt(2)".into(), 9));
        assert_eq!(insert("1+2", 3..3, "sqrt("), ("1+2sqrt(".into(), 8));
        // Only functions wrap: a digit replaces the selection.
        assert_eq!(insert("1+2", 0..1, "7"), ("7+2".into(), 1));
    }

    #[test]
    fn backspace_at_cursor() {
        assert_eq!(backspace("123", 3..3), ("12".into(), 2));
        assert_eq!(backspace("123", 1..1), ("23".into(), 0));
        assert_eq!(backspace("123", 0..0), ("123".into(), 0));
        assert_eq!(backspace("", 0..0), ("".into(), 0));
        assert_eq!(backspace("1×π2", 3..3), ("1×2".into(), 2));
        assert_eq!(backspace("1×π2", 1..3), ("12".into(), 1));
    }

    #[test]
    fn minus_on_empty_input_subtracts_from_ans() {
        assert_eq!(insert_text("-", "", true), "ans-");
        assert_eq!(insert_text("-", "  ", true), "ans-");
        assert_eq!(insert_text("-", "", false), "-");
        assert_eq!(insert_text("-", "5", true), "-");
        assert_eq!(insert_text("*", "", true), "*");
    }

    #[test]
    fn every_label_has_a_glyph() {
        use egui::epaint::text::{FontDefinitions, Fonts, TextOptions};
        let mut fonts = Fonts::new(TextOptions::default(), FontDefinitions::default());
        for k in NUMBERS.iter().chain(&BITS).chain(&FUNCS).chain([&COMMIT]) {
            let text = k.label.replace('^', "");
            assert!(fonts.has_glyphs(&font(k), &text), "no glyph: {}", k.label);
        }
    }

    #[test]
    fn inserted_text_lexes() {
        let ans = crate::engine::Value::from(1);
        let settings = crate::engine::Settings::default();
        for k in NUMBERS.iter().chain(&BITS).chain(&FUNCS) {
            let Act::Insert(text) = k.act else { continue };
            let sample = match text {
                t if t.ends_with('(') => format!("{t}1)"),
                "0x" => "0x1".into(),
                "0b" => "0b1".into(),
                "," => "max(1,2)".into(),
                "(" | ")" => "(1)".into(),
                "~" => "~1".into(),
                "." => "1.5".into(),
                t if t.len() == 1 && t.chars().all(|c| c.is_ascii_hexdigit()) => format!("0x{t}"),
                t => format!("1{t}1"),
            };
            let sample = match text {
                "!" => "3!".into(),
                "pi" | "e" | "ans" => text.to_string(),
                _ => sample,
            };
            assert!(
                crate::engine::eval(&sample, Some(&ans), &settings).is_ok(),
                "{sample} (from key {})",
                k.label
            );
        }
    }
}
