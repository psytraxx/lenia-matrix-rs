//! The show in a window, full screen by default, a frame per refresh of
//! the display (vsync).

use std::sync::Arc;
use std::time::Instant;

use winit::application::ApplicationHandler;
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Fullscreen, Window, WindowId};

use crate::Stage;
use crate::gpu::Gpu;
use crate::soundcard::Soundcard;

struct Running {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gpu: Gpu,
    stage: Stage<Soundcard>,
}

struct App {
    instance: wgpu::Instance,
    audio: Option<Soundcard>,
    clock: Instant,
    running: Option<Running>,
}

/// Runs until the window is closed.
pub fn run(instance: wgpu::Instance, audio: Soundcard, clock: Instant) {
    let event_loop = EventLoop::new().expect("no display");
    let mut app = App { instance, audio: Some(audio), clock, running: None };
    event_loop.run_app(&mut app).expect("display failed");
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let Some(audio) = self.audio.take() else { return };
        let attributes = Window::default_attributes()
            .with_title("Lenia")
            .with_fullscreen(Some(Fullscreen::Borderless(None)));
        let window = Arc::new(event_loop.create_window(attributes).expect("cannot open a window"));
        window.set_cursor_visible(false);
        let surface = self.instance.create_surface(window.clone()).expect("cannot draw to the window");
        let gpu = Gpu::new(&self.instance, Some(&surface));
        let caps = surface.get_capabilities(&gpu.adapter);
        // The colours are meant as they are (gamma 1.0): no sRGB encoding.
        let format = caps.formats.iter().copied().find(|&f| f == f.remove_srgb_suffix()).unwrap_or(caps.formats[0]);
        let size = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 2,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        surface.configure(&gpu.device, &config);
        let stage = Stage::new(&gpu, format, audio, self.clock);
        window.request_redraw();
        self.running = Some(Running { window, surface, config, gpu, stage });
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(r) = self.running.as_mut() else { return };
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::KeyboardInput { event: KeyEvent { logical_key, state: ElementState::Pressed, .. }, .. } => {
                match logical_key.as_ref() {
                    Key::Named(NamedKey::Escape) | Key::Character("q") => event_loop.exit(),
                    Key::Named(NamedKey::F11) | Key::Character("f") => {
                        let full = r.window.fullscreen().is_some();
                        r.window.set_fullscreen((!full).then_some(Fullscreen::Borderless(None)));
                        r.window.set_cursor_visible(full);
                    }
                    _ => {}
                }
            }
            WindowEvent::Resized(size) => {
                r.config.width = size.width.max(1);
                r.config.height = size.height.max(1);
                r.surface.configure(&r.gpu.device, &r.config);
            }
            WindowEvent::RedrawRequested => {
                let frame = match r.surface.get_current_texture() {
                    wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
                    wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                        r.surface.configure(&r.gpu.device, &r.config);
                        r.window.request_redraw();
                        return;
                    }
                    _ => {
                        r.window.request_redraw();
                        return;
                    }
                };
                let view = frame.texture.create_view(&Default::default());
                r.stage.frame(Instant::now(), &view, (r.config.width, r.config.height));
                r.window.pre_present_notify();
                r.gpu.queue.present(frame);
                r.window.request_redraw();
            }
            _ => {}
        }
    }
}
