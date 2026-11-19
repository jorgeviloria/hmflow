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
        let mut app = Self {
            state: State::default(),
            camera,
            gpu_ready,
            capture: std::env::var_os("HMF_SCREENSHOT").map(|path| Capture {
                path: path.into(),
                frames: 0,
                done: Default::default(),
            }),
        };
        if let Some(mode) = std::env::var_os("HMF_DEMO") {
            match mode.to_str() {
                Some("form") => app.state.open_new_project(),
                Some("modal") => {
                    app.load_sample(crate::design::SAMPLES[0].2);
                    app.state.open_point_modal();
                }
                _ => {
                    app.load_sample(crate::design::SAMPLES[0].2);
                }
            }
        }
        app
    }
}

impl App {
    pub(crate) fn frame_project(&mut self) {
        if let Some(project) = &self.state.project {
            self.camera.frame(project.mesh.center, project.mesh.radius);
        }
    }

    pub(crate) fn generate(&mut self) -> bool {
        let generated = self.state.generate_from_form();
        if generated {
            self.frame_project();
        }
        generated
    }

    pub(crate) fn load_sample(&mut self, point: crate::design::DesignPoint) -> bool {
        let generated = self.state.generate_sample(point);
        if generated {
            self.frame_project();
        }
        generated
    }

    pub(crate) fn undo(&mut self) {
        if self.state.undo() {
            self.frame_project();
        }
    }

    pub(crate) fn redo(&mut self) {
        if self.state.redo() {
            self.frame_project();
        }
    }

    pub(crate) fn primary_generate(&mut self) {
        if self.state.form.is_some() && !self.state.point_modal {
            self.generate();
        } else if self.state.project.is_some() {
            self.state.open_point_modal();
        } else {
            self.state.open_new_project();
        }
    }

    pub(crate) fn command(&mut self, label: &str) {
        match label {
            "Nuevo" => self.state.open_new_project(),
            "Punto" => self.state.open_point_modal(),
            "Generar" => self.primary_generate(),
            "Ejemplo" => {
                self.load_sample(crate::design::SAMPLES[0].2);
            }
            "Guardar" => self.state.say("Guardar · Fase 2"),
            "Abrir" => self.state.say("Abrir · Fase 2"),
            _ => self.state.say(format!("{label} · Fase 2")),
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
