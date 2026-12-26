#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod app;
mod input;
mod jellyfin;
mod motion;
mod platform;
mod player;

use app::App;
use eframe::egui;

fn main() -> eframe::Result<()> {
    let opts = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default()
            .with_title("aster · Jellyfin")
            .with_fullscreen(true),
        ..Default::default()
    };
    eframe::run_native(
        "aster",
        opts,
        Box::new(|cc| {
            input::install_native_phases();
            let mut app = App::new(&cc.egui_ctx);
            app.restore_session(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
}
