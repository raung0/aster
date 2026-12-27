#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod input;
mod motion;
#[cfg(not(target_arch = "wasm32"))]
mod phone;
mod player;

use app::App;
use aster_core::{jellyfin, platform};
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
            // Install native wheel phases before egui starts consuming input.
            input::install_native_phases();
            app::glow::init(cc);
            let mut app = App::new(&cc.egui_ctx);
            #[cfg(not(target_arch = "wasm32"))]
            // The local phone controller is optional; the desktop app still runs if it cannot bind.
            match phone::Controller::start(&cc.egui_ctx) {
                Ok(controller) => {
                    eprintln!("Phone touchpad: {}", controller.url);
                    app.phone = Some(controller);
                }
                Err(err) => eprintln!("Could not start phone touchpad: {err}"),
            }
            app.restore_session(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
}
