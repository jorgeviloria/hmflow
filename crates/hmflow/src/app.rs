//! Aplicación de escritorio de HMFlow.

use eframe::egui;
use eframe::egui_wgpu;

use crate::shell;
use crate::state::State;
use crate::viewport3d::{self, camera::Camera};

pub(crate) struct App {
    pub state: State,
    pub camera: Camera,
    pub gpu_ready: bool,
    capture: Option<Capture>,
}

struct Capture {
    path: std::path::PathBuf,
    frames: u32,
    done: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl App {
    pub(crate) fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let (gpu_ready, camera) = if let Some(render_state) = &cc.wgpu_render_state {
            let depth = egui_wgpu::depth_format_from_bits(24, 0)
                .unwrap_or(egui_wgpu::wgpu::TextureFormat::Depth24Plus);
            (viewport3d::install(render_state, depth), Camera::default())
        } else {
            (false, Camera::default())
        };
        Self {
            state: State::default(),
            camera,
            gpu_ready,
            capture: std::env::var_os("HMF_SCREENSHOT").map(|path| Capture {
                path: path.into(),
                frames: 0,
                done: Default::default(),
            }),
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if let Some(capture) = &mut self.capture {
            capture_step(ui.ctx(), capture);
        }
        shell::show(self, ui);
        if !self.gpu_ready {
            ui.ctx().request_repaint();
        }
    }
}

fn capture_step(ctx: &eframe::egui::Context, capture: &mut Capture) {
    capture.frames += 1;
    ctx.request_repaint();
    if capture.frames == 6 {
        let path = capture.path.clone();
        let done = capture.done.clone();
        let callback = eframe::egui::ScreenshotCallback::new(move |image| {
            let [width, height] = image.size;
            let mut bytes = format!("P6\n{width} {height}\n255\n").into_bytes();
            for pixel in &image.pixels {
                bytes.extend_from_slice(&[pixel.r(), pixel.g(), pixel.b()]);
            }
            if let Err(error) = std::fs::write(&path, bytes) {
                eprintln!("no se pudo guardar la captura: {error}");
            }
            done.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Screenshot(callback));
    }
    if capture.done.load(std::sync::atomic::Ordering::SeqCst) {
        ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Close);
    }
}
