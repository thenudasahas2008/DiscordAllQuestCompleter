#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod discord;
mod engine;
mod session;
mod updater;

use app::QuestStudioApp;
use eframe::egui;
use tracing_subscriber::EnvFilter;

fn main() -> eframe::Result<()> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("Failed to create Tokio runtime");

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Discord Quest Studio")
            .with_inner_size([1060.0, 720.0])
            .with_min_inner_size([820.0, 540.0]),
        ..Default::default()
    };

    let mut runtime_opt = Some(runtime);
    eframe::run_native(
        "Discord Quest Studio",
        native_options,
        Box::new(move |cc| {
            let rt = runtime_opt
                .take()
                .expect("eframe creator closure called more than once");
            Ok(Box::new(QuestStudioApp::new(cc, rt)))
        }),
    )
}
