//! Aplicación de escritorio de HMFlow.

use eframe::egui;
use eframe::egui_wgpu;

use crate::shell;
use crate::state::{GeometryTab, Pending, State, UiError};
use crate::viewport3d::{self, camera::Camera};

pub(crate) struct App {
    pub state: State,
    pub camera: Camera,
    pub(crate) start_guide_open: bool,
    gpu_ready: bool,
    recent_view: (bool, bool),
    capture: Option<Capture>,
    last_title: String,
}

struct Capture {
    path: std::path::PathBuf,
    frames: u32,
    done: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl App {
    pub(crate) fn new() -> Self {
        let mut app = Self {
            state: State::default(),
            camera: Camera::default(),
            start_guide_open: false,
            gpu_ready: false,
            recent_view: (false, false),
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
                    app.load_demo_sample(crate::design::SAMPLES[0].2);
                    app.state.open_point_modal();
                }
                Some("curves") => {
                    app.load_demo_sample(crate::design::SAMPLES[0].2);
                    app.state.open_curves();
                }
                Some("diagnostics") => {
                    app.load_demo_sample(crate::design::SAMPLES[0].2);
                    app.state.open_diagnostics();
                }
                Some("report") => {
                    app.load_demo_sample(crate::design::SAMPLES[0].2);
                    app.state.open_report();
                }
                Some("geometry") => {
                    app.load_demo_sample(crate::design::SAMPLES[0].2);
                    app.state.open_geometry(GeometryTab::Meridian);
                }
                Some("plan") => {
                    app.load_demo_sample(crate::design::SAMPLES[0].2);
                    app.state.open_geometry(GeometryTab::Plan);
                }
                Some("summary") => {
                    app.load_demo_sample(crate::design::SAMPLES[0].2);
                    app.state.open_summary();
                }
                Some("meridian") => {
                    app.load_demo_sample(crate::design::SAMPLES[0].2);
                    app.state.open_meridian_sketch();
                }
                Some("material" | "material_3d") => {
                    app.load_demo_sample(crate::design::SAMPLES[0].2);
                    app.state.open_material();
                    if mode == "material_3d"
                        && let (Some(editor), Some(project)) =
                            (&mut app.state.material_editor, &app.state.project)
                    {
                        editor.view_3d = true;
                        editor.cutaway = true;
                        editor.update_mesh(project);
                    }
                }
                Some("blade") => {
                    app.load_demo_sample(crate::design::SAMPLES[0].2);
                    app.state.open_blade_editor();
                }
                Some("4hh") => {
                    let point = crate::design::SAMPLES
                        .iter()
                        .find(|(name, _, _)| *name == "4HH 1800")
                        .map(|(_, _, point)| *point)
                        .expect("el ejemplo 4HH 1800 está en la lista");
                    app.load_demo_sample(point);
                }
                Some("semiaxial") => {
                    if app.state.generate_semiaxial_sample() {
                        app.frame_project();
                    }
                }
                _ => {
                    app.load_demo_sample(crate::design::SAMPLES[0].2);
                }
            }
        }
        app
    }
}

impl App {
    pub(crate) fn frame_project(&mut self) {
        if let Some(scene) = &self.state.cad_scene {
            self.camera.frame(scene.center, scene.radius);
        } else if let Some(project) = &self.state.project {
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

    fn load_demo_sample(&mut self, point: crate::design::DesignPoint) {
        if self.state.generate_sample(point) {
            self.frame_project();
        }
    }

    pub(crate) fn undo(&mut self) {
        if self.can_leave_meridian() && self.state.undo() {
            self.frame_project();
        }
    }

    pub(crate) fn redo(&mut self) {
        if self.can_leave_meridian() && self.state.redo() {
            self.frame_project();
        }
    }

    pub(crate) fn primary_generate(&mut self) {
        if !self.can_leave_meridian() {
            return;
        }
        if self.state.form.is_some() && !self.state.point_modal {
            self.generate();
        } else if self.state.project.is_some() {
            self.state.open_point_modal();
        } else {
            self.state.open_new_project();
        }
    }

    fn can_leave_meridian(&mut self) -> bool {
        let message = if self.state.meridian_has_draft() {
            "Aplica o cancela el croquis del canal antes de cambiar de herramienta."
        } else if self.state.material_has_draft() {
            "Aplica o cancela el borrador de material antes de cambiar de herramienta."
        } else {
            return true;
        };
        self.state.error = Some(UiError::message("Cambios sin aplicar", message));
        false
    }

    fn show_material(&mut self, view_3d: bool) {
        self.state.open_material();
        if let (Some(editor), Some(workspace)) =
            (&mut self.state.material_editor, &self.state.project)
            && editor.view_3d != view_3d
        {
            editor.view_3d = view_3d;
            if view_3d {
                editor.update_mesh(workspace);
                let mesh = editor.mesh.as_ref().unwrap_or(&workspace.mesh);
                self.camera.frame(mesh.center, mesh.radius);
            }
        }
    }

    pub(crate) fn command(&mut self, label: &str) {
        if self.state.sketch_open {
            match label {
                "Ajustar" => {
                    self.state.sketch_need_fit = true;
                    return;
                }
                "Rejilla" => {
                    self.state.sketch_grid = !self.state.sketch_grid;
                    return;
                }
                "Cancelar croquis" => {
                    self.state.close_sketch();
                    return;
                }
                "Aplicar y ver 3D" | "Aplicar e ir a álabes" => {
                    if self.state.apply_meridian() {
                        self.frame_project();
                        if label == "Aplicar e ir a álabes" {
                            self.state.open_blade_editor();
                        }
                    }
                    return;
                }

                _ => {}
            }
        }
        if let (Some(editor), Some(workspace)) =
            (&mut self.state.material_editor, &self.state.project)
        {
            match label {
                "Ajustar" => {
                    editor.zoom = 1.0;
                    editor.pan = egui::Vec2::ZERO;
                    editor.fit_z = None;
                    return;
                }
                "Ajuste · 1 mm" => {
                    editor.snap = !editor.snap;
                    return;
                }
                "En corte" => {
                    editor.cutaway = !editor.cutaway;
                    editor.update_mesh(workspace);
                    return;
                }
                "Aplicar material" => {
                    if editor.error.is_none() && self.state.apply_material() {
                        self.frame_project();
                        self.state.open_meridian_sketch();
                    }
                    return;
                }
                "Cancelar material" => {
                    self.state.open_meridian_sketch();
                    return;
                }
                "Material" | "Material 2D" | "Material 3D" => {
                    self.show_material(label == "Material 3D");
                    return;
                }
                _ => {}
            }
        }
        let same_channel =
            self.state.sketch_open && matches!(label, "Editar meridiano" | "Canal hidráulico");
        if !same_channel
            && !matches!(label, "Buscar" | "Guardar" | "Guardar como…")
            && !self.can_leave_meridian()
        {
            return;
        }
        if self
            .state
            .project
            .as_ref()
            .is_some_and(|workspace| workspace.special_rotor().is_some())
        {
            match label {
                "Álabes" | "Diámetros" | "Editar meridiano" | "Canal hidráulico" | "Meridiano"
                | "Geometría 2D" | "Planta" | "Resumen" => {
                    self.state.open_blade_editor();
                    return;
                }
                "Aspiración"
                | "Material"
                | "Material 2D"
                | "Material 3D"
                | "Exportar STEP…"
                | "Resultados"
                | "Campos"
                | "Sección"
                | "Lengua"
                | "Salida"
                | "Curvas"
                | "H(Q)"
                | "η(Q)"
                | "NPSHr(Q)"
                | "P(Q)"
                | "Informe"
                | "Vista previa"
                | "Exportar JSON…"
                | "Exportar informe…"
                | "Exportar geometría…"
                | "Exportar meridiano…"
                | "Exportar planta…"
                | "Exportar ambos…" => {
                    self.state.say("El rodete activo usa dimensionamiento manual. Consulta sus cotas en Álabe → Configuración.");
                    return;
                }
                _ => {}
            }
        }
        match label {
            "Nuevo" => self.state.open_new_project(),
            "Punto" | "Fluido" => self.state.open_point_modal(),
            "Álabes" | "Diámetros" => self.state.open_impeller(),
            "Aspiración" => self.state.open_aspiration(),
            "Material" | "Material 2D" | "Material 3D" => {
                self.show_material(label == "Material 3D")
            }
            "Exportar STEP…" => self.state.export_material_step(),
            "Álabe" | "Álabe β(r)" | "Editar álabe" | "Líneas medias" => {
                self.state
                    .open_blade_tab(crate::shell::blade::BladeTab::MeanLines);
            }
            "Propiedades" => {
                self.state
                    .open_blade_tab(crate::shell::blade::BladeTab::Properties);
            }
            "Perfiles" | "Perfiles y bordes" => {
                self.state
                    .open_blade_tab(crate::shell::blade::BladeTab::Edges);
            }
            "Flujo 2D" | "Flujo y diagnósticos" => {
                self.state
                    .open_blade_tab(crate::shell::blade::BladeTab::FlowAndDiagnostics);
            }
            "Editar meridiano" | "Canal hidráulico" => self.state.open_meridian_sketch(),
            "Meridiano" | "Geometría 2D" => self.state.open_geometry(GeometryTab::Meridian),
            "Planta" => self.state.open_geometry(GeometryTab::Plan),
            "Resultados" | "Campos" | "Sección" | "Lengua" | "Salida" => {
                self.state.open_results();
            }
            "Curvas" | "H(Q)" | "η(Q)" | "NPSHr(Q)" | "P(Q)" => self.state.open_curves(),
            "Diagnósticos" => self.state.open_diagnostics(),
            "Informe" | "Vista previa" => self.state.open_report(),
            "Resumen" => self.state.open_summary(),
            "Exportar JSON…" => self.state.export_report(),
            "Exportar informe…" => self.state.open_report(),
            "Exportar geometría…" => self.state.open_geometry(GeometryTab::Meridian),
            "Exportar meridiano…" => self.state.export_geometry(GeometryTab::Meridian),
            "Exportar planta…" => self.state.export_geometry(GeometryTab::Plan),
            "Exportar ambos…" => self.state.export_both_geometry(),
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
                self.state.request_sample(0);
            }
            "Abrir" | "Abrir…" => self.state.request_open(),
            "Guardar" => {
                self.state.save();
            }
            "Guardar como…" => {
                self.state.save_as();
            }
            _ => self
                .state
                .say(format!("{label} todavía no tiene un modal en este visor.")),
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if let Some(capture) = &mut self.capture {
            capture_step(ui.ctx(), capture);
        }
        self.guard_close(ui.ctx());
        if self.state.project_loading().is_none() && !self.start_guide_open {
            self.handle_keys(ui.ctx());
        }
        self.update_title(ui.ctx());
        self.state.poll_recent_paths();
        let recent_view = (self.state.start, ui.input(|input| input.focused));
        if recent_view.0 && (!self.recent_view.0 || (recent_view.1 && !self.recent_view.1)) {
            self.state.check_recent_paths(ui.ctx());
        }
        self.recent_view = recent_view;
        if !self.gpu_ready
            && self.state.project.is_some()
            && let Some(render_state) = frame.wgpu_render_state()
        {
            let depth = egui_wgpu::depth_format_from_bits(24, 0)
                .unwrap_or(egui_wgpu::wgpu::TextureFormat::Depth24Plus);
            self.gpu_ready = viewport3d::install(render_state, depth);
        }
        self.state.poll_material_export(ui.ctx());
        self.state.poll_cad_build(ui.ctx());
        if self.state.cad_needs_frame {
            self.state.cad_needs_frame = false;
            self.frame_project();
        }
        shell::show(self, ui);
        if self.state.pending.is_none()
            && let Some(label) = self.state.project_loading()
        {
            let modal =
                egui::Modal::new(egui::Id::unique("hmflow_project_loading")).show(ui.ctx(), |ui| {
                    ui.set_min_width(260.0);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(egui::RichText::new(label).size(15.0).strong());
                    });
                    ui.add_space(8.0);
                    ui.button("Cancelar")
                });
            if modal.inner.clicked() || ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                self.state.cancel_project_load();
            } else if self.state.poll_project_load(ui.ctx()) {
                self.frame_project();
            }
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
            return;
        }
        if self.state.palette_open {
            if escape {
                ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
                self.state.palette_open = false;
            }
            return;
        }
        if escape && self.state.material_editor.is_some() && !typing {
            let cancel_tool = self
                .state
                .material_editor
                .as_mut()
                .is_some_and(|editor| editor.escape_tool());
            if !cancel_tool {
                self.command("Cancelar material");
            }
        } else if escape && self.state.curves_open {
            self.state.curves_open = false;
        } else if escape && self.state.diagnostics_open {
            self.state.diagnostics_open = false;
        } else if escape && self.state.report_open {
            self.state.report_open = false;
        } else if escape && self.state.geometry_open {
            self.state.geometry_open = false;
        } else if escape && self.state.summary_open {
            self.state.summary_open = false;
        } else if escape && self.state.sketch_open {
            self.state.close_sketch();
        } else if escape && self.state.blade_open {
            self.state.close_blade_editor();
        } else if escape && self.state.impeller_open {
            self.state.impeller_open = false;
        } else if escape && self.state.results_open {
            self.state.results_open = false;
        }
        if !typing
            && let Some(editor) = self.state.material_editor.as_mut()
            && !editor.view_3d
        {
            use crate::material::SketchTool;
            let (line, arc, straight, trim, dimension, horizontal, vertical, delete) =
                ctx.input(|input| {
                    let plain = !input.modifiers.command && !input.modifiers.ctrl;
                    (
                        plain && input.key_pressed(egui::Key::L),
                        plain && input.key_pressed(egui::Key::A),
                        plain && input.key_pressed(egui::Key::R),
                        plain && input.key_pressed(egui::Key::X),
                        plain && input.key_pressed(egui::Key::D),
                        plain && input.key_pressed(egui::Key::H),
                        plain && input.key_pressed(egui::Key::V),
                        input.key_pressed(egui::Key::Delete)
                            || input.key_pressed(egui::Key::Backspace),
                    )
                });
            if line {
                editor.arm(SketchTool::Line);
            } else if arc {
                editor.arm(SketchTool::Arc);
            } else if straight {
                editor.arm(SketchTool::Straight);
            } else if trim {
                editor.arm(SketchTool::Trim);
            } else if dimension {
                editor.arm(SketchTool::Dimension);
            } else if horizontal {
                editor.arm(SketchTool::Horizontal);
            } else if vertical {
                editor.arm(SketchTool::Vertical);
            } else if delete && let Some(crate::material::Selection::Node(index)) = editor.selection
            {
                editor.delete_node(index);
            }
        }
        if save {
            self.state.save();
        } else if open {
            self.command("Abrir…");
        } else if new {
            self.command("Nuevo");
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
