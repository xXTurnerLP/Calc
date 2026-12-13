use crate::engine::{self, AngleUnit, Settings, Value};
use dashu::integer::UBig;
use eframe::egui::{self, Color32, FontId, Key, RichText, Stroke, TextFormat, text::LayoutJob};

const DIM: Color32 = Color32::from_gray(110);
const ERROR: Color32 = Color32::from_rgb(240, 100, 100);
const INPUT_SIZE: f32 = 20.0;
const RESULT_SIZE: f32 = 30.0;
/// Longer results are shortened on screen; the full value stays available for copying.
const MAX_SHOWN_CHARS: usize = 1000;

pub struct App {
    input: String,
    settings: Settings,
    /// The last committed result, used by `ans` and leading-operator chaining.
    ans: Option<Value>,
    /// The last successful evaluation of the current input. Kept (dimmed) while the input is
    /// incomplete or wrong, so the result never flickers away while typing.
    preview: Option<(Value, String)>,
    error: Option<engine::Error>,
    /// Committed steps, oldest first. In memory only until the history store lands (R-40).
    steps: Vec<Step>,
}

struct Step {
    expr: String,
    result: String,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        Self {
            input: String::new(),
            settings: Settings::default(),
            ans: None,
            preview: None,
            error: None,
            steps: Vec::new(),
        }
    }

    fn evaluate(&mut self) {
        if self.input.trim().is_empty() {
            self.preview = None;
            self.error = None;
            return;
        }
        match engine::eval(&self.input, self.ans.as_ref(), &self.settings) {
            Ok(v) => {
                let text = engine::decimal(&v, self.settings.digits);
                self.preview = Some((v, text));
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
    }

    fn commit(&mut self) {
        if self.error.is_some() {
            return;
        }
        let Some((value, text)) = self.preview.take() else {
            return;
        };
        self.steps.push(Step {
            expr: self.input.trim().to_string(),
            result: text,
        });
        self.ans = Some(value);
        self.input.clear();
    }

    fn cycle_angle(&mut self) {
        self.settings.angle = match self.settings.angle {
            AngleUnit::Deg => AngleUnit::Rad,
            AngleUnit::Rad => AngleUnit::Grad,
            AngleUnit::Grad => AngleUnit::Deg,
        };
        self.evaluate();
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let (enter, escape, alt_a) = ui.input_mut(|i| {
            (
                // Consumed so the text field never sees Enter: it would drop focus, and a key typed
                // in the same frame (fast typing right after Enter) would be lost.
                i.consume_key(egui::Modifiers::NONE, Key::Enter),
                i.consume_key(egui::Modifiers::NONE, Key::Escape),
                i.consume_key(egui::Modifiers::ALT, Key::A),
            )
        });
        if alt_a {
            self.cycle_angle();
        }
        if escape {
            self.input.clear();
            self.evaluate();
        }

        let mono = FontId::monospace;
        egui::Panel::bottom("input").show(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let angle = match self.settings.angle {
                    AngleUnit::Deg => "DEG",
                    AngleUnit::Rad => "RAD",
                    AngleUnit::Grad => "GRAD",
                };
                let button = egui::Button::new(RichText::new(angle).font(mono(13.0)));
                if ui.add(button).on_hover_text("Angle unit (Alt+A)").clicked() {
                    self.cycle_angle();
                }

                let err_span = self.error.as_ref().map(|e| e.span.clone());
                let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, _wrap: f32| {
                    let text = buf.as_str();
                    let normal = TextFormat {
                        font_id: mono(INPUT_SIZE),
                        color: ui.visuals().text_color(),
                        ..Default::default()
                    };
                    let mut job = LayoutJob::default();
                    match &err_span {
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
                    ui.fonts_mut(|f| f.layout_job(job))
                };
                let edit = egui::TextEdit::singleline(&mut self.input)
                    .hint_text("Type an expression…  (* 2 continues from the last result)")
                    .desired_width(f32::INFINITY)
                    .layouter(&mut layouter);
                let response = ui.add(edit);
                response.request_focus();
                if response.changed() {
                    self.evaluate();
                }
                if enter {
                    self.commit();
                }
            });

            if let Some((value, text)) = &self.preview {
                let color = if self.error.is_some() {
                    DIM
                } else {
                    ui.visuals().strong_text_color()
                };
                fit_number(ui, &shorten(text), RESULT_SIZE, color);
                if let Some(frac) = fraction(value) {
                    fit_number(ui, &format!("= {frac}"), 16.0, DIM);
                }
            }
            if let Some(e) = &self.error {
                ui.label(RichText::new(&e.msg).color(ERROR));
            }
            ui.add_space(6.0);
        });

        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .stick_to_bottom(true)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for step in &self.steps {
                        ui.label(RichText::new(&step.expr).font(mono(14.0)).color(DIM));
                        let color = ui.visuals().text_color();
                        fit_number(ui, &shorten(&step.result), 16.0, color);
                        ui.add_space(6.0);
                    }
                });
        });
    }
}

/// A right-aligned number that shrinks to fit the width (down to a readable minimum), then
/// wraps. Never clipped: a calculator must not hide digits.
fn fit_number(ui: &mut egui::Ui, text: &str, size: f32, color: Color32) {
    const MIN_SIZE: f32 = 14.0;
    let width = ui.available_width();
    let natural = ui
        .fonts_mut(|f| f.layout_no_wrap(text.to_owned(), FontId::monospace(size), color))
        .size()
        .x;
    let size = if natural > width {
        (size * width / natural).max(MIN_SIZE.min(size))
    } else {
        size
    };
    ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
        let text = RichText::new(text)
            .font(FontId::monospace(size))
            .color(color);
        ui.add(egui::Label::new(text).wrap());
    });
}

fn shorten(s: &str) -> String {
    if s.len() <= MAX_SHOWN_CHARS {
        return s.to_string();
    }
    format!("{}… ({} digits)", &s[..MAX_SHOWN_CHARS], s.len())
}

/// "1/3" for exact non-integers whose decimal form doesn't terminate (0.5 already says it all).
fn fraction(v: &Value) -> Option<String> {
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

    fn frac(src: &str) -> Option<String> {
        fraction(&engine::eval(src, None, &Settings::default()).unwrap())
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
