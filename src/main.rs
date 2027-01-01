#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod audio;
mod background;
mod bidi;
mod bus;
mod calls;
mod cli;
mod dictation;
mod dictionary;
mod drive;
mod focus;
mod fonts;
mod lang;
mod llm;
mod local_ai;
mod markdown;
mod models;
mod session;
mod settings;
mod store;
mod transcribe;
mod ui;

/// The icon of the window and the taskbar. A Mac takes it from Hed.app instead.
fn icon() -> egui::IconData {
    if cfg!(target_os = "macos") {
        return egui::IconData::default();
    }
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon/hed.png")).unwrap_or_default()
}

fn main() -> eframe::Result {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    // Route whisper.cpp's own messages through `log` instead of printing them.
    whisper_rs::install_logging_hooks();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let hidden = args == [background::FLAG];
    if !args.is_empty() && !hidden {
        let result = cli::run(&args);
        local_ai::stop();
        std::process::exit(match result {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("hed: {e:#}");
                1
            }
        });
    }
    if !background::only_copy() {
        if !hidden {
            background::tell_running(false);
        }
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Hed")
            .with_icon(icon())
            .with_inner_size([1200.0, 800.0])
            .with_min_inner_size([760.0, 480.0])
            // The small window has rounded corners, and all windows share one setup.
            .with_transparent(true),
        ..Default::default()
    };
    eframe::run_native(
        "Hed",
        options,
        Box::new(|cc| Ok(Box::new(app::HedApp::new(cc, hidden)))),
    )
}
