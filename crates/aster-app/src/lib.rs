#[cfg(target_arch = "wasm32")]
mod app;
#[cfg(target_arch = "wasm32")]
mod input;
#[cfg(target_arch = "wasm32")]
use aster_core::jellyfin;
#[cfg(target_arch = "wasm32")]
mod motion;
#[cfg(target_arch = "wasm32")]
use aster_core::platform;
#[cfg(target_arch = "wasm32")]
#[path = "web_player.rs"]
mod player;
#[cfg(target_arch = "wasm32")]
mod web_pointer;

#[cfg(not(target_arch = "wasm32"))]
pub fn start() {
    eprintln!("Build aster-web for wasm32-unknown-unknown");
}

#[cfg(target_arch = "wasm32")]
pub fn start() {
    use wasm_bindgen::JsCast;

    wasm_bindgen_futures::spawn_local(async {
        let canvas = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("aster"))
            .and_then(|element| element.dyn_into::<web_sys::HtmlCanvasElement>().ok())
            .expect("missing aster canvas");

        eframe::WebRunner::new()
            .start(
                canvas.clone(),
                eframe::WebOptions::default(),
                Box::new(move |cc| {
                    app::glow::init(cc);
                    let mut app = app::App::new(&cc.egui_ctx);
                    app.pointer_lock = web_pointer::PointerLock::install(canvas, &cc.egui_ctx);
                    app.restore_session(&cc.egui_ctx);
                    Ok(Box::new(app))
                }),
            )
            .await
            .expect("aster web startup failed");
    });
}
