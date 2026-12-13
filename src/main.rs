// Release builds on Windows are GUI apps: no console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Calc")
            .with_inner_size([900.0, 600.0])
            .with_min_inner_size([360.0, 240.0]),
        ..Default::default()
    };
    eframe::run_native("Calc", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

struct App {
    input: String,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        Self {
            input: String::new(),
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            let input = egui::TextEdit::singleline(&mut self.input)
                .font(egui::TextStyle::Monospace)
                .hint_text("Type an expression…")
                .desired_width(f32::INFINITY);
            ui.add(input).request_focus();
        });
    }
}
