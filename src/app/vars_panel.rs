//! The variables panel (R-11): every variable and its value, sorted by name. Clicking a row
//! types the name at the input cursor, like a keypad key.

use super::App;
use super::keypad::insert;
use super::widgets::{ACCENT, DIM, WARN, mono, shorten};
use crate::engine;
use eframe::egui::{
    self, Align, Layout, RichText, Sense, Stroke, TextFormat, collapsing_header::CollapsingState,
    text::LayoutJob,
};

enum Action {
    Insert(String),
    Copy(String, String),
    Delete(String),
    ClearAll,
}

impl App {
    pub(super) fn vars_panel(&mut self, ui: &mut egui::Ui) {
        if self.vars.is_empty() {
            let hint = RichText::new("No variables yet: x = 5 defines one").color(DIM);
            ui.label(hint);
            return;
        }
        let mut vars: Vec<(&String, String)> = self
            .vars
            .iter()
            .map(|(name, v)| (name, engine::decimal(v, self.settings.digits)))
            .collect();
        vars.sort();

        let id = egui::Id::unique("vars-panel");
        // Asking to clear all lives in egui memory: it's a passing state, not app state.
        let confirm_id = id.with("confirm-clear");
        let confirming = ui.data(|d| d.get_temp::<bool>(confirm_id).unwrap_or(false));
        let mut action = None;
        let header = CollapsingState::load_with_default_open(ui.ctx(), id, self.vars_open)
            .show_header(ui, |ui| {
                ui.label(RichText::new("Variables").strong());
                ui.label(RichText::new(vars.len().to_string()).color(DIM));
            });
        let open = header.is_open();
        header.body_unindented(|ui| {
            for (name, value) in &vars {
                if let Some(a) = row(ui, name, value) {
                    action = Some(a);
                }
            }
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                if !confirming {
                    if ui.small_button("Clear all…").clicked() {
                        ui.data_mut(|d| d.insert_temp(confirm_id, true));
                    }
                    return;
                }
                let what = match vars.len() {
                    1 => "the only variable".to_string(),
                    n => format!("all {n} variables"),
                };
                ui.label(RichText::new(format!("Delete {what}?")).color(WARN));
                let delete = egui::Button::new(RichText::new("Delete").color(WARN))
                    .stroke(Stroke::new(1.0, WARN));
                if ui.add(delete).clicked() {
                    action = Some(Action::ClearAll);
                }
                if ui.button("Cancel").clicked() {
                    ui.data_mut(|d| d.insert_temp(confirm_id, false));
                }
            });
        });
        if open != self.vars_open {
            self.vars_open = open;
            self.save_state("vars_open", if open { "1" } else { "0" });
        }

        let ctx = ui.ctx().clone();
        match action {
            Some(Action::Insert(name)) => {
                self.edit_input(&ctx, |input, sel| insert(input, sel, &name));
                ctx.request_repaint();
            }
            Some(Action::Copy(name, value)) => self.copy(&ctx, &value, &name),
            Some(Action::Delete(name)) => {
                self.vars.remove(&name);
                self.vars_changed();
                self.toast(&ctx, format!("Deleted {name}"));
            }
            Some(Action::ClearAll) => {
                let n = self.vars.len();
                self.vars.clear();
                self.vars_changed();
                ctx.data_mut(|d| d.insert_temp(confirm_id, false));
                self.toast(&ctx, format!("Deleted {n} variables"));
            }
            None => {}
        }
    }

    /// Save the variables, and re-evaluate: the input may use one that just went away.
    pub(super) fn vars_changed(&mut self) {
        self.save_vars();
        self.evaluate();
    }
}

/// `name = value`, truncated to the width, then copy and delete buttons on the right. A click
/// on the text inserts the name; right-click offers the same actions.
fn row(ui: &mut egui::Ui, name: &str, value: &str) -> Option<Action> {
    let mut action = None;
    // The outer row keeps the right-to-left layout one line high.
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let delete = egui::Button::new(RichText::new("×").font(mono(14.0))).small();
            if ui
                .add(delete)
                .on_hover_text(format!("Delete {name}"))
                .clicked()
            {
                action = Some(Action::Delete(name.to_string()));
            }
            let copy = ui.small_button("copy").on_hover_text("Copy the value");
            if copy.clicked() {
                action = Some(Action::Copy(name.to_string(), value.to_string()));
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let format = |color| TextFormat {
                    font_id: mono(13.0),
                    color,
                    ..Default::default()
                };
                let mut job = LayoutJob::default();
                job.append(name, 0.0, format(ACCENT));
                job.append(" = ", 0.0, format(DIM));
                job.append(value, 0.0, format(ui.visuals().text_color()));
                let text = egui::Label::new(job)
                    .truncate()
                    .show_tooltip_when_elided(false)
                    .selectable(false)
                    .sense(Sense::click());
                let response = ui.add(text);
                if response.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let response = response
                    .on_hover_text(format!("{name} = {}\nClick to type {name}", shorten(value)));
                if response.clicked() {
                    action = Some(Action::Insert(name.to_string()));
                }
                response.context_menu(|ui| {
                    if ui.button(format!("Type {name}")).clicked() {
                        action = Some(Action::Insert(name.to_string()));
                    }
                    if ui.button("Copy value").clicked() {
                        action = Some(Action::Copy(name.to_string(), value.to_string()));
                    }
                    if ui.button("Delete").clicked() {
                        action = Some(Action::Delete(name.to_string()));
                    }
                });
            });
        });
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delete_glyph_exists() {
        use egui::epaint::text::{FontDefinitions, Fonts, TextOptions};
        let mut fonts = Fonts::new(TextOptions::default(), FontDefinitions::default());
        assert!(fonts.has_glyphs(&mono(14.0), "×"));
    }
}
