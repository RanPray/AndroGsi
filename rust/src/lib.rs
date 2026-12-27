//! AndroGsi: a whole Android from a GSI's zip, inside an app, without root. The app (wgpu and winit) is built on the same
//! author's Androi and AndroPC; `system.rs` imports the ROM, `machine.rs` starts it with AndroGsi's own kernel and vendor side.
#[cfg(target_os = "android")]
mod android;
pub mod androbios;
pub mod androgpu;
pub mod andronet;
pub mod apk;
pub mod atlas;
pub mod cover;
pub mod draw;
pub mod gfx;
pub mod i18n;
pub mod input;
pub mod keys;
pub mod logs;
pub mod machine;
pub mod rom;
pub mod settings;
pub mod speed;
pub mod root;
pub mod payload;
pub mod system;
pub mod ui;
pub mod vhost;
pub mod virgl;

use std::sync::{Arc, OnceLock};
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

pub const VERSION: &str = concat!(env!("CARGO_PKG_VERSION_MAJOR"), ".", env!("CARGO_PKG_VERSION_MINOR"));
/// The commit an APK of GitHub Actions was built from.
pub fn build() -> &'static str { option_env!("GITHUB_SHA").and_then(|s| s.get(..7)).unwrap_or("local") }

static DATA_DIR: OnceLock<std::path::PathBuf> = OnceLock::new();
/// The app's private folder; elsewhere ANDROGSI_DATA, or a folder for temporary files.
pub fn data_dir() -> std::path::PathBuf {
    DATA_DIR.get_or_init(|| std::env::var_os("ANDROGSI_DATA").map_or_else(|| std::env::temp_dir().join("androgsi"), Into::into)).clone()
}

static PROXY: OnceLock<EventLoopProxy<()>> = OnceLock::new();
/// Something to show changed on another thread.
pub fn wake() { if let Some(p) = PROXY.get() { let _ = p.send_event(()); } }

pub fn instance(display: Option<Box<dyn wgpu::wgt::WgpuHasDisplayHandle>>) -> wgpu::Instance {
    let mut d = wgpu::InstanceDescriptor::new_without_display_handle();
    d.backends = wgpu::Backends::VULKAN | wgpu::Backends::GL;
    d.display = display;
    wgpu::Instance::new(d)
}

pub async fn device(instance: &wgpu::Instance, surface: Option<&wgpu::Surface<'_>>) -> Option<(wgpu::Adapter, wgpu::Device, wgpu::Queue)> {
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::LowPower, compatible_surface: surface, ..Default::default() })
        .await
        .ok()?;
    log::info!("GPU: {:?}", adapter.get_info());
    let desc = wgpu::DeviceDescriptor {
        label: Some("androgsi"),
        required_limits: wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()),
        memory_hints: wgpu::MemoryHints::MemoryUsage,
        ..Default::default()
    };
    let (d, q) = adapter.request_device(&desc).await.ok()?;
    Some((adapter, d, q))
}

struct Gfx { window: Arc<Window>, surface: wgpu::Surface<'static>, config: wgpu::SurfaceConfiguration }

struct App {
    instance: Option<wgpu::Instance>,
    adapter: Option<wgpu::Adapter>,
    renderer: Option<gfx::Renderer>,
    atlas: atlas::Atlas,
    ui: ui::Ui,
    gfx: Option<Gfx>,
    last: Instant,
    cursor: (f32, f32),
    mouse_down: bool,
    /// Frames in which the system bars' sizes are still asked for: the view attaches a little after the window.
    insets: u32,
}

impl App {
    fn scale(&self) -> f32 { self.gfx.as_ref().map_or(1.0, |g| g.window.scale_factor() as f32) }
    fn redraw(&self) { if let Some(g) = &self.gfx { g.window.request_redraw(); } }

    fn resize(&mut self, w: u32, h: u32) {
        let (Some(g), Some(r)) = (&mut self.gfx, &self.renderer) else { return };
        (g.config.width, g.config.height) = (w.max(1), h.max(1));
        g.surface.configure(&r.device, &g.config);
        let s = g.window.scale_factor() as f32;
        (self.ui.w, self.ui.h) = (w as f32 / s, h as f32 / s);
        self.insets = 60;
        self.redraw();
    }

    fn draw(&mut self) {
        let s = self.scale();
        let (Some(g), Some(r)) = (&self.gfx, &mut self.renderer) else { return };
        let frame = match g.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            _ => { g.surface.configure(&r.device, &g.config); return; }
        };
        let mut d = draw::Draw::new(&mut self.atlas, s);
        self.ui.build(&mut d);
        let f = d.f;
        r.render(&f, &mut self.atlas, g.config.width, g.config.height, s);
        let view = frame.texture.create_view(&Default::default());
        r.present(&view, g.config.format);
        g.window.pre_present_notify();
        r.queue.present(frame);
    }
}

#[cfg(target_os = "android")]
impl App {
    fn android_events(&mut self) {
        use android::Event::*;
        let s = self.scale();
        for e in std::mem::take(&mut *android::EVENTS.lock().unwrap()) {
            match e {
                Touch(id, phase, x, y) => self.ui.touch(id as u64, phase as u8, x / s, y / s),
                Key(4, _, down) => if down && !self.ui.back() { android::to_back(); },
                Key(code, 0, down) => match keys::sign(code) {
                    // Shift comes before the key and goes after it.
                    Some(k) if down => for (k, on) in [(42, true), (k, true), (k, false), (42, false)] { self.ui.key(k, on); },
                    Some(_) => {}
                    None => { self.ui.key(keys::from_android(code), down); }
                },
                Key(_, scan, down) => { self.ui.key(scan as u16, down); }
            }
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.gfx.is_some() { return; }
        let window = Arc::new(el.create_window(Window::default_attributes().with_title("AndroGsi").with_inner_size(winit::dpi::LogicalSize::new(393, 852))).expect("window"));
        let inst = self.instance.get_or_insert_with(|| instance(Some(Box::new(el.owned_display_handle()))));
        let surface = inst.create_surface(window.clone()).expect("surface");
        if self.renderer.is_none() {
            let (a, dev, q) = pollster::block_on(device(inst, Some(&surface))).expect("no usable GPU");
            self.ui.gpu = a.get_info().name;
            self.adapter = Some(a);
            self.renderer = Some(gfx::Renderer::new(dev, q));
        }
        let size = window.inner_size();
        let (w, h) = (size.width.max(1), size.height.max(1));
        let adapter = self.adapter.as_ref().unwrap();
        let caps = surface.get_capabilities(adapter);
        let mut config = surface.get_default_config(adapter, w, h).expect("surface config");
        config.format = caps.formats.iter().copied().find(|f| !f.has_srgb_suffix()).unwrap_or(caps.formats[0]);
        config.present_mode = wgpu::PresentMode::Fifo;
        config.desired_maximum_frame_latency = 2;
        self.gfx = Some(Gfx { window, surface, config });
        self.resize(w, h);
        self.last = Instant::now();
    }

    // Android destroys the native window when the app goes to the background.
    fn suspended(&mut self, _el: &ActiveEventLoop) { self.gfx = None; }

    fn user_event(&mut self, _el: &ActiveEventLoop, _: ()) {
        #[cfg(target_os = "android")]
        self.android_events();
        self.redraw();
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, ev: WindowEvent) {
        let s = self.scale();
        match ev {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(sz) => self.resize(sz.width, sz.height),
            WindowEvent::ScaleFactorChanged { .. } => if let Some(g) = &self.gfx { let sz = g.window.inner_size(); self.resize(sz.width, sz.height); },
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                let dt = (now - self.last).as_secs_f32().min(0.05);
                self.last = now;
                let mut moving = self.ui.update(dt);
                if self.insets > 0 {
                    self.insets -= 1;
                    moving = true;
                    #[cfg(target_os = "android")]
                    if let Some((top, bottom)) = android::system_bar_insets() { (self.ui.top, self.ui.bottom) = (top as f32 / s, bottom as f32 / s); }
                }
                self.draw();
                if moving { self.redraw(); }
            }
            WindowEvent::Touch(t) => {
                let phase = match t.phase { TouchPhase::Started => 0, TouchPhase::Moved => 1, _ => 2 };
                self.ui.touch(t.id, phase, t.location.x as f32 / s, t.location.y as f32 / s);
                self.redraw();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = (position.x as f32 / s, position.y as f32 / s);
                if self.mouse_down { self.ui.touch(0, 1, self.cursor.0, self.cursor.1); self.redraw(); }
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                self.mouse_down = state == ElementState::Pressed;
                self.ui.touch(0, if self.mouse_down { 0 } else { 2 }, self.cursor.0, self.cursor.1);
                self.redraw();
            }
            WindowEvent::MouseWheel { delta, .. } => {
                self.ui.wheel(match delta { MouseScrollDelta::LineDelta(_, y) => -y * 48.0, MouseScrollDelta::PixelDelta(p) => -p.y as f32 / s });
                self.redraw();
            }
            WindowEvent::Focused(true) => {
                #[cfg(target_os = "android")]
                {
                    draw::NIGHT.store(android::night(), std::sync::atomic::Ordering::Relaxed);
                    if let Some((kind, name, uri)) = android::picked() {
                        match kind.as_str() {
                            "name" => self.ui.rename(&name),
                            "cover" => if self.ui.cover_file().is_some_and(|p| android::cover(&uri, &p.to_string_lossy())) { self.ui.load_covers(); } else { self.ui.toast(tr!("This file cannot be read")); },
                            _ => match android::open_uri(&uri) {
                                Some(f) if kind == "apk" => self.ui.open_apk(f, &name),
                                Some(f) => self.ui.open_rom(f, &name),
                                None => self.ui.toast(tr!("This file cannot be read")),
                            },
                        }
                    }
                }
                self.ui.look_again();
                self.redraw();
            }
            WindowEvent::KeyboardInput { event, .. } => {
                #[cfg(not(target_os = "android"))]
                if let Some(k) = winit::platform::scancode::PhysicalKeyExtScancode::to_scancode(event.physical_key) {
                    if !event.repeat && self.ui.key(k as u16, event.state == ElementState::Pressed) { return self.redraw(); }
                }
                let back = matches!(event.logical_key, Key::Named(NamedKey::GoBack | NamedKey::BrowserBack | NamedKey::Escape));
                if back && event.state == ElementState::Pressed && !event.repeat {
                    if !self.ui.back() {
                        #[cfg(target_os = "android")]
                        android::to_back();
                    }
                    self.redraw();
                }
            }
            _ => {}
        }
    }

    // Asleep until the next input or `wake`: no frames and no battery for a picture that stays as it is.
    fn about_to_wait(&mut self, el: &ActiveEventLoop) { el.set_control_flow(ControlFlow::Wait); }
}

pub fn run(event_loop: EventLoop<()>) {
    log::info!("AndroGsi {VERSION} ({}) on {} {}", build(), std::env::consts::OS, std::env::consts::ARCH);
    let _ = PROXY.set(event_loop.create_proxy());
    system::clean();
    let mut app = App {
        instance: None, adapter: None, renderer: None, atlas: atlas::Atlas::new(), ui: ui::Ui::new(), gfx: None,
        last: Instant::now(), cursor: (0.0, 0.0), mouse_down: false, insets: 60,
    };
    event_loop.run_app(&mut app).expect("event loop");
}

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    use winit::platform::android::EventLoopBuilderExtAndroid;
    if let Some(p) = app.internal_data_path() { let _ = DATA_DIR.set(p); }
    logs::init();
    android::init(&app);
    i18n::set(&android::language());
    draw::NIGHT.store(android::night(), std::sync::atomic::Ordering::Relaxed);
    // The activity came back in a process that already ran one: winit allows one event loop per process.
    let event_loop = match EventLoop::builder().with_android_app(app.clone()).build() {
        Ok(e) => e,
        Err(e) => { log::warn!("event loop: {e:?}, restarting"); android::restart(); return; }
    };
    run(event_loop);
}
