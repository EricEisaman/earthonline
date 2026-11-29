//! GPU setup. View only. Owns surface, context, renderer, targets.
//! Event driven: spawn a task, send Gfx back on a channel when ready.
//! No polling, no timeouts, no fallback.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use eo_render::scene::Scene;
use eo_render::{GpuContext, GpuOptions, Renderer, Targets};
use winit::window::Window;

use crate::log;

pub(crate) struct Gfx {
    pub(crate) window: Arc<Window>,
    pub(crate) surface: wgpu::Surface<'static>,
    pub(crate) config: wgpu::SurfaceConfiguration,
    pub(crate) ctx: GpuContext,
    pub(crate) renderer: Renderer,
    pub(crate) targets: Targets,
}

impl Gfx {
    pub(crate) fn resize(&mut self, w: u32, h: u32) {
        if w == 0 || h == 0 {
            return;
        }
        self.config.width = w;
        self.config.height = h;
        self.surface.configure(&self.ctx.device, &self.config);
        self.targets = Targets::new(&self.ctx.device, w, h, self.config.format, 1);
    }
}

pub(crate) fn spawn_gfx(window: Arc<Window>, scene: Arc<Scene>) -> Receiver<Gfx> {
    let (tx, rx) = channel::<Gfx>();
    wasm_bindgen_futures::spawn_local(async move {
        let mut opts = GpuOptions::default();
        opts.bounded_draws = true;
        opts.indirect_validation = false;
        let instance = GpuContext::create_instance(&opts);
        let surface = match instance.create_surface(window.clone()) {
            Ok(s) => s,
            Err(e) => {
                log(&format!("surface: {e}"));
                return;
            }
        };
        let ctx = match GpuContext::new_async(instance, Some(&surface), opts).await {
            Ok(c) => c,
            Err(e) => {
                log(&format!("gpu: {e:#}"));
                return;
            }
        };
        let size = window.inner_size();
        let caps = surface.get_capabilities(&ctx.adapter);
        let format = caps.formats.iter().copied().find(|f| f.is_srgb()).unwrap_or(caps.formats[0]);
        let mut config = match surface.get_default_config(&ctx.adapter, size.width.max(1), size.height.max(1)) {
            Some(c) => c,
            None => {
                log("surface unsupported by adapter");
                return;
            }
        };
        config.format = format;
        config.present_mode = wgpu::PresentMode::AutoVsync;
        surface.configure(&ctx.device, &config);
        let renderer = match Renderer::new(&ctx, &scene, format, 1) {
            Ok(r) => r,
            Err(e) => {
                log(&format!("renderer: {e:#}"));
                return;
            }
        };
        let targets = Targets::new(&ctx.device, config.width, config.height, format, 1);
        log(&format!(
            "adapter {} ({:?}); {} objects, {} triangles",
            ctx.info.name, ctx.info.backend, scene.stats.objects, scene.stats.triangles
        ));
        let _ = tx.send(Gfx {
            window,
            surface,
            config,
            ctx,
            renderer,
            targets,
        });
    });
    rx
}