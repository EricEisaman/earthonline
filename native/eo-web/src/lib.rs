//! Earth Online web port, proper src only.
//! Thin root: start + log + module declarations.
//! Same data, same decoders, same scene builder, same renderer as native.

mod app;
mod fetch;
mod gfx;
mod world;
#[cfg(target_arch = "wasm32")]
mod cpp_new;

use wasm_bindgen::prelude::*;
use winit::event_loop::EventLoop;
#[cfg(target_arch = "wasm32")] use winit::platform::web::EventLoopExtWebSys;

pub(crate) fn log(s: &str) {
    web_sys::console::log_1(&s.into());
}

#[wasm_bindgen(start)]
pub fn start() {
    wasm_bindgen_futures::spawn_local(async {
        match world::load_scene().await {
            Ok(data) => {
                let event_loop = match EventLoop::new() {
                    Ok(e) => e,
                    Err(e) => {
                        log(&format!("event loop: {e}"));
                        return;
                    }
                };
                let mut app = app::App::new(data);
                #[cfg(target_arch = "wasm32")]
                event_loop.spawn_app(app);
                #[cfg(not(target_arch = "wasm32"))]
                let _ = event_loop.run_app(&mut app);
            }
            Err(e) => {
                log(&format!("load failed: {e}"));
            }
        }
    });
}