//! App. Controller only. Owns window, camera, input, frame loop.
//! No scene building here, no GPU setup here. Those live in world and gfx.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use eo_render::camera::Camera;
use eo_render::scene::Scene;
use glam::Vec3;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{DeviceEvent, ElementState, MouseButton, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::platform::web::WindowExtWebSys;
use winit::window::{Window, WindowId};

use crate::gfx::{Gfx, spawn_gfx};
use crate::log;
use crate::world::SceneData;

pub(crate) struct App {
    scene: Arc<Scene>,
    window: Option<Arc<Window>>,
    gfx: Option<Gfx>,
    gpu_rx: Option<Receiver<Gfx>>,
    gpu_started: bool,
    cam: Camera,
    keys: HashSet<KeyCode>,
    looking: bool,
    last_cursor: Option<(f64, f64)>,
    last_ms: f64,
    fps_frames: u32,
    fps_t_ms: f64,
    first_frame_reported: bool,
}

impl App {
    pub(crate) fn new(data: SceneData) -> Self {
        let cam = Camera::new(
            Vec3::new(data.spawn[0], data.ground + 1.7, data.spawn[1]),
            0.8,
            0.0,
            1.0,
        );
        let now = js_sys::Date::now();
        Self {
            scene: Arc::new(data.scene),
            window: None,
            gfx: None,
            gpu_rx: None,
            gpu_started: false,
            cam,
            keys: HashSet::new(),
            looking: false,
            last_cursor: None,
            last_ms: now,
            fps_frames: 0,
            fps_t_ms: now,
            first_frame_reported: false,
        }
    }

    fn start_gpu(&mut self) {
        if self.gpu_started {
            return;
        }
        self.gpu_started = true;
        let window = match &self.window {
            Some(w) => w.clone(),
            None => return,
        };
        self.gpu_rx = Some(spawn_gfx(window, self.scene.clone()));
    }

    fn resize(&mut self, w: u32, h: u32) {
        let Some(g) = self.gfx.as_mut() else { return };
        g.resize(w, h);
        self.cam.aspect = w as f32 / h as f32;
    }

    fn step_camera(&mut self, dt: f32) {
        let k = |c| self.keys.contains(&c);
        let mut speed = 12.0;
        if k(KeyCode::ShiftLeft) || k(KeyCode::ShiftRight) {
            speed *= 5.0;
        }
        if k(KeyCode::ControlLeft) {
            speed *= 0.2;
        }
        let f = self.cam.forward();
        let r = self.cam.right();
        let mut m = Vec3::ZERO;
        if k(KeyCode::KeyW) {
            m += f;
        }
        if k(KeyCode::KeyS) {
            m -= f;
        }
        if k(KeyCode::KeyD) {
            m += r;
        }
        if k(KeyCode::KeyA) {
            m -= r;
        }
        if k(KeyCode::KeyE) {
            m += Vec3::Y;
        }
        if k(KeyCode::KeyQ) {
            m -= Vec3::Y;
        }
        self.cam.eye += m.normalize_or_zero() * speed * dt;
    }

    fn set_looking(&mut self, on: bool) {
        self.looking = on;
        self.last_cursor = None;
        if let Some(g) = &self.gfx {
            use winit::window::CursorGrabMode;
            if on {
                let _ = g
                    .window
                    .set_cursor_grab(CursorGrabMode::Locked)
                    .or_else(|_| g.window.set_cursor_grab(CursorGrabMode::Confined));
            } else {
                let _ = g.window.set_cursor_grab(CursorGrabMode::None);
            }
            g.window.set_cursor_visible(!on);
        }
    }

    fn redraw(&mut self) {
        let now = js_sys::Date::now();
        let dt = ((now - self.last_ms) / 1000.0) as f32;
        let dt = dt.clamp(0.0, 0.1);
        self.last_ms = now;
        self.step_camera(dt);
        let Some(g) = self.gfx.as_mut() else { return };
        let frame = match g.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            _ => {
                g.surface.configure(&g.ctx.device, &g.config);
                return;
            }
        };
        let view = frame.texture.create_view(&Default::default());
        g.renderer.update(&g.ctx.queue, &self.cam);
        let mut enc = g.ctx.device.create_command_encoder(&Default::default());
        let (attach, resolve) = match &g.targets.msaa {
            Some(m) => (m, Some(&view)),
            None => (&view, None),
        };
        log("encode start");
        g.renderer.encode(&mut enc, attach, resolve, &g.targets.depth, None);
        log("encode done");
        g.ctx.queue.submit([enc.finish()]);
        g.window.pre_present_notify();
        g.ctx.queue.present(frame);
        if !self.first_frame_reported {
            self.first_frame_reported = true;
            log("first presented frame");
        }
        self.fps_frames += 1;
        let el = (now - self.fps_t_ms) / 1000.0;
        if el >= 1.0 {
            g.window.set_title(&format!(
                "Earth Online - {:.0} fps ({:.2} ms)",
                self.fps_frames as f64 / el,
                el * 1e3 / self.fps_frames as f64
            ));
            self.fps_frames = 0;
            self.fps_t_ms = now;
            log(&format!("camera eye {:?} yaw {:.3} pitch {:.3}", self.cam.eye, self.cam.yaw, self.cam.pitch));
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_none() {
            let attrs = Window::default_attributes()
                .with_title("Earth Online")
                .with_inner_size(PhysicalSize::new(1920u32, 1080u32));
            let window = match el.create_window(attrs) {
                Ok(w) => Arc::new(w),
                Err(e) => {
                    log(&format!("window: {e}"));
                    return;
                }
            };
            let _ = window.canvas();
            self.window = Some(window);
            self.start_gpu();
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(s) => self.resize(s.width, s.height),
            WindowEvent::Focused(false) => {
                self.keys.clear();
                self.set_looking(false);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                log(&format!("mouse {:?} {:?}", button, state));
                if state == ElementState::Pressed && button == MouseButton::Right {
                    let on = !self.looking;
                    self.set_looking(on);
                    log(&format!("looking {}", on));
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if self.looking {
                    let x = position.x;
                    let y = position.y;
                    if let Some((lx, ly)) = self.last_cursor {
                        let dx = (x - lx) as f32;
                        let dy = (y - ly) as f32;
                        self.cam.yaw += dx * 0.0025;
                        self.cam.pitch = (self.cam.pitch - dy * 0.0025).clamp(-1.5, 1.5);
                    }
                    self.last_cursor = Some((x, y));
                } else {
                    self.last_cursor = None;
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    match event.state {
                        ElementState::Pressed => {
                            if code == KeyCode::Escape {
                                if self.looking {
                                    self.set_looking(false);
                                } else {
                                    el.exit();
                                }
                            }
                            if code == KeyCode::KeyF {
                                log(&format!(
                                    "camera eye {:?} yaw {:.3} pitch {:.3}",
                                    self.cam.eye, self.cam.yaw, self.cam.pitch
                                ));
                            }
                            self.keys.insert(code);
                        }
                        ElementState::Released => {
                            self.keys.remove(&code);
                        }
                    }
                }
            }
            WindowEvent::RedrawRequested => self.redraw(),
            _ => {}
        }
    }

    fn device_event(&mut self, _el: &ActiveEventLoop, _id: winit::event::DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = event {
            if self.looking {
                self.cam.yaw += delta.0 as f32 * 0.0025;
                self.cam.pitch = (self.cam.pitch - delta.1 as f32 * 0.0025).clamp(-1.5, 1.5);
            }
        }
    }

    fn about_to_wait(&mut self, _el: &ActiveEventLoop) {
        if let Some(rx) = &self.gpu_rx {
            if let Ok(gfx) = rx.try_recv() {
                self.gfx = Some(gfx);
                self.gpu_rx = None;
            }
        }
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }
}