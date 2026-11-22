//! Aplicación de escritorio de HMFlow.

use eframe::egui;
use eframe::egui_wgpu;

use crate::shell;
use crate::state::{Pending, State};
use crate::viewport3d::{self, camera::Camera};

pub(crate) struct App {
    pub state: State,
    pub camera: Camera,
    pub gpu_ready: bool,
    capture: Option<Capture>,
    last_title: String,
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
            last_title: String::new(),
        };
        app.state.load_recents();
        if let Some(mode) = std::env::var_os("HMF_DEMO") {
            match mode.to_str() {
                Some("form") => app.state.open_new_project(),
                Some("modal") => {
                    app.load_sample(crate::design::SAMPLES[0].2);
                    app.state.open_point_modal();
                }
                Some("curves") => {
                    app.load_sample(crate::design::SAMPLES[0].2);
                    app.state.open_curves();
                }
                Some("4hh") => {
                    let point = crate::design::SAMPLES
                        .iter()
                        .find(|(name, _, _)| *name == "4HH 1800")
                        .map(|(_, _, point)| *point)
                        .expect("el ejemplo 4HH 1800 está en la lista");
                    app.load_sample(point);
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
        let Some(index) = crate::design::SAMPLES
            .iter()
            .position(|(_, _, sample)| *sample == point)
        else {
            let generated = self.state.generate_sample(point);
            if generated {
                self.frame_project();
            }
            return generated;
        };
        let generated = self.state.request_sample(index);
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
            "Punto" | "Fluido" => self.state.open_point_modal(),
            "Álabes" | "Diámetros" | "Meridiano" | "Álabe β(r)" => self.state.open_impeller(),
            "Resultados" | "Informe" | "Diagnósticos" | "Campos" | "Sección" | "Lengua"
            | "Salida" => {
                self.state.open_results();
            }
            "Curvas" | "H(Q)" | "η(Q)" | "NPSHr(Q)" | "P(Q)" => self.state.open_curves(),
            "Recalcular" => {
                self.state.recalculate(false);
                self.frame_project();
            }
            "Reseleccionar" => {
                self.state.recalculate(true);
                self.frame_project();
            }
            "Generar" => self.primary_generate(),
            "Inicio" => self.state.open_start(),
            "Buscar" => self.state.open_palette(),
            "Ejemplo" => {
                self.load_sample(crate::design::SAMPLES[0].2);
            }
            "Abrir" | "Abrir…" => self.state.request_open(),
            "Guardar" => {
                self.state.save();
            }
            "Guardar como…" => {
                self.state.save_as();
            }
            "Exportar informe…" | "Exportar geometría…" | "Exportar meridiano…" => {
                self.state
                    .say("Exportar llega en el tramo 2: primero el proyecto y las curvas.");
            }
            _ => self
                .state
                .say(format!("{label} todavía no tiene un modal en este visor.")),
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if let Some(capture) = &mut self.capture {
            capture_step(ui.ctx(), capture);
        }
        self.guard_close(ui.ctx());
        self.update_title(ui.ctx());
        self.handle_keys(ui.ctx());
        shell::show(self, ui);
        if !self.gpu_ready {
            ui.ctx().request_repaint();
        }
    }
}

impl App {
    fn guard_close(&mut self, ctx: &egui::Context) {
        if self.capture.is_some() || self.state.allow_close {
            return;
        }
        let requested = ctx.input(|input| input.viewport().close_requested());
        if requested && self.state.dirty() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.state.pending.is_none() {
                self.state.pending = Some(Pending::Quit);
            }
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let title = self.state.title();
        if title != self.last_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
    }
}

impl App {
    fn handle_keys(&mut self, ctx: &egui::Context) {
        let typing = ctx.egui_wants_keyboard_input();
        let (palette, escape, undo, redo, save, open, new) = ctx.input(|input| {
            let command = input.modifiers.command || input.modifiers.ctrl;
            let palette = input.key_pressed(egui::Key::K) && command
                || (input.key_pressed(egui::Key::S)
                    && !command
                    && !typing
                    && !self_palette_blocked(input));
            let undo =
                command && input.key_pressed(egui::Key::Z) && !input.modifiers.shift && !typing;
            let redo = command
                && !typing
                && (input.key_pressed(egui::Key::Y)
                    || (input.key_pressed(egui::Key::Z) && input.modifiers.shift));
            let save = command && !typing && input.key_pressed(egui::Key::S);
            let open = command && !typing && input.key_pressed(egui::Key::O);
            let new = command && !typing && input.key_pressed(egui::Key::N);
            (
                palette,
                input.key_pressed(egui::Key::Escape),
                undo,
                redo,
                save,
                open,
                new,
            )
        });
        if palette {
            if self.state.palette_open {
                self.state.palette_open = false;
            } else {
                self.state.open_palette();
            }
        } else if escape && self.state.palette_open {
            self.state.palette_open = false;
        } else if escape && self.state.curves_open {
            self.state.curves_open = false;
        } else if escape && self.state.impeller_open {
            self.state.impeller_open = false;
        } else if escape && self.state.results_open {
            self.state.results_open = false;
        }
        if save {
            self.state.save();
        } else if open {
            self.state.request_open();
        } else if new {
            self.state.open_new_project();
        } else if undo {
            self.undo();
        } else if redo {
            self.redo();
        }
    }
}

fn self_palette_blocked(input: &egui::InputState) -> bool {
    input.modifiers.shift || input.modifiers.alt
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
