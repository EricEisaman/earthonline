use std::sync::Arc;
use wasm_bindgen::prelude::*;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::platform::web::WindowExtWebSys;
use winit::window::{Window, WindowId};

struct Gfx {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
}

struct App {
    gfx: Option<Gfx>,
    pending: bool,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.gfx.is_some() || self.pending {
            return;
        }
        self.pending = true;
        let attrs = Window::default_attributes()
            .with_title("Earth Online web")
            .with_inner_size(PhysicalSize::new(1280u32, 720u32));
        let window = match el.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                web_sys::console::log_1(&format!("window failed: {e}").into());
                return;
            }
        };
        // winit 0.30 on web does not auto-append its canvas: put it in the DOM.
        if let Some(canvas) = window.canvas() {
            if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
                if let Some(body) = doc.body() {
                    let _ = body.append_child(&canvas);
                    web_sys::console::log_1(&"canvas appended".into());
                }
            }
        }
        wasm_bindgen_futures::spawn_local(async move {
            let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
            let surface = match instance.create_surface(window.clone()) {
                Ok(s) => s,
                Err(e) => {
                    web_sys::console::log_1(&format!("surface failed: {e}").into());
                    return;
                }
            };
            let adapter = match instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::HighPerformance,
                    force_fallback_adapter: false,
                    compatible_surface: Some(&surface),
                    apply_limit_buckets: false,
                })
                .await
            {
                Ok(a) => a,
                Err(e) => {
                    web_sys::console::log_1(&format!("adapter failed: {e}").into());
                    return;
                }
            };
            let (device, queue) = match adapter
                .request_device(&wgpu::DeviceDescriptor::default())
                .await
            {
                Ok(v) => v,
                Err(e) => {
                    web_sys::console::log_1(&format!("device failed: {e}").into());
                    return;
                }
            };
            let caps = surface.get_capabilities(&adapter);
            let format = caps.formats.iter().copied().find(|f| f.is_srgb()).unwrap_or(caps.formats[0]);
            let size = window.inner_size();
            let size = winit::dpi::PhysicalSize::new(size.width.min(2048).max(1), size.height.min(2048).max(1));
            let mut config = match surface.get_default_config(&adapter, size.width.max(1), size.height.max(1)) {
                Some(c) => c,
                None => {
                    web_sys::console::log_1(&"surface unsupported".into());
                    return;
                }
            };
            config.format = format;
            config.present_mode = wgpu::PresentMode::AutoVsync;
            surface.configure(&device, &config);
            web_sys::console::log_1(&format!("web gpu ready: {} {:?}", adapter.get_info().name, adapter.get_info().backend).into());
            wasm_bindgen_futures::spawn_local(async { let r = gloo_net::http::Request::get("sf-city.json.gz").send().await; match r { Ok(resp) => { let bytes = resp.binary().await.unwrap_or_default(); web_sys::console::log_1(&format!("fetch sf-city: {} bytes, status {}", bytes.len(), resp.status()).into()); } Err(e) => { web_sys::console::log_1(&format!("fetch failed: {e}").into()); } } });
            // Store via a one-shot: the App is not reachable here, so we stash in a global.
            GFX.with(|g| {
                *g.borrow_mut() = Some(Gfx { window, surface, device, queue, config });
            });
        });
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(s) => {
                GFX.with(|g| {
                    if let Some(gfx) = g.borrow_mut().as_mut() {
                        if s.width > 0 && s.height > 0 {
                            gfx.config.width = s.width.min(2048);
                            gfx.config.height = s.height.min(2048);
                            gfx.surface.configure(&gfx.device, &gfx.config);
                        }
                    }
                });
            }
            WindowEvent::RedrawRequested => {
                GFX.with(|g| {
                    if let Some(gfx) = g.borrow_mut().as_mut() {
                        let frame = match gfx.surface.get_current_texture() {
                            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
                            _ => {
                                gfx.surface.configure(&gfx.device, &gfx.config);
                                return;
                            }
                        };
                        let view = frame.texture.create_view(&Default::default());
                        let mut enc = gfx.device.create_command_encoder(&Default::default());
                        {
                            let _pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                                label: Some("clear"),
                                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                    view: &view,
                                    resolve_target: None,
                                    ops: wgpu::Operations {
                                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.05, g: 0.10, b: 0.20, a: 1.0 }),
                                        store: wgpu::StoreOp::Store,
                                    },
                                    depth_slice: None,
                                })],
                                depth_stencil_attachment: None,
                                timestamp_writes: None,
                                occlusion_query_set: None,
                                multiview_mask: None,
                            });
                        }
                        gfx.queue.submit([enc.finish()]);
                        gfx.window.pre_present_notify();
                        gfx.queue.present(frame);
                    }
                });
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _el: &ActiveEventLoop) {
        GFX.with(|g| {
            if let Some(gfx) = g.borrow().as_ref() {
                gfx.window.request_redraw();
            }
        });
    }
}

thread_local! {
    static GFX: std::cell::RefCell<Option<Gfx>> = const { std::cell::RefCell::new(None) };
}

#[wasm_bindgen(start)]
pub fn start() -> Result<(), JsValue> {
    web_sys::console::log_1(&"eo-web start".into());
    let event_loop = EventLoop::new().map_err(|e| JsValue::from_str(&format!("{e}")))?;
    let mut app = App { gfx: None, pending: false };
    event_loop.run_app(&mut app).map_err(|e| JsValue::from_str(&format!("{e}")))?;
    Ok(())
}
