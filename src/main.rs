// Release builds on Windows are GUI apps: no console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod engine;
mod history;

fn main() -> eframe::Result {
    let (db, warning) = open_history();
    let options = eframe::NativeOptions {
        viewport: app::viewport(&db).with_icon(std::sync::Arc::new(app::icon::window_icon())),
        ..Default::default()
    };
    eframe::run_native(
        "Calc",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc, db, warning)))),
    )
}

/// Open the history database, or fall back to an in-memory one with a warning, so the
/// calculator always starts.
fn open_history() -> (history::History, Option<String>) {
    let opened = history::data_dir()
        .ok_or_else(|| "no data directory found".to_string())
        .and_then(|dir| {
            std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            history::History::open(&dir.join("history.db")).map_err(|e| e.to_string())
        });
    match opened {
        Ok(db) => (db, None),
        Err(e) => (
            history::History::open_in_memory().expect("in-memory SQLite always opens"),
            Some(format!(
                "History can't be saved ({e}). This session will be lost on exit."
            )),
        ),
    }
}
