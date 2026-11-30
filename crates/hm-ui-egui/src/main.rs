//! Ventana de HidroMac Flow con egui: abre, edita el punto, guarda y exporta.
//!
//! Vive en su propio workspace, con su job `ui-egui` en el CI.
//! Ejecutar con `cargo run --manifest-path crates/hm-ui-egui/Cargo.toml`.

mod bar;
mod blade_beta;
mod catalogue;
mod commands;
mod craft;
mod curves;
mod diagnostics;
mod icons;
mod inputs;
mod inspector;
mod meridian;
mod meridian_arc;
mod meridian_constraints;
mod meridian_fillet;
mod meridian_segments;
mod model;
mod plan;
mod prefs;
mod ribbon;
mod session;
mod step_panel;
mod steps;
mod summary;
mod theme;

use eframe::egui;
use hm_formula::Registry;

use model::{FieldErrors, Outcome, build_project, compute};
use session::Session;
use step_panel::step_panel;
use steps::Step;

use bar::top_bar;
use curves::curves;
use diagnostics::diagnostics_panel;
use inputs::point_view;
use inspector::inspector_panel;
use meridian::meridian_view;
use plan::plan_view;
use summary::summary;

fn main() -> eframe::Result {
    let prefs = prefs::Prefs::load();
    let size = std::env::var("HMF_SIZE")
        .ok()
        .and_then(|text| {
            let (width, height) = text.split_once('x')?;
            Some([width.parse().ok()?, height.parse().ok()?])
        })
        .or(prefs.window)
        .unwrap_or([1360.0, 860.0]);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("HidroMac Flow")
            .with_inner_size(size)
            .with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "HidroMac Flow",
        options,
        Box::new(move |cc| {
            theme::install(&cc.egui_ctx);
            prefs.apply_theme(&cc.egui_ctx);
            if let Some(preference) =
                theme::theme_from_env(std::env::var("HMF_THEME").ok().as_deref())
            {
                cc.egui_ctx.set_theme(preference);
            }
            Ok(Box::new(App::new(prefs.clone())))
        }),
    )
}

struct App {
    session: Session,
    outcome: Option<Outcome>,
    errors: FieldErrors,
    selected: &'static str,
    step: Step,
    registry: Registry,
    /// Captura de pantalla para revisar la interfaz sin abrirla a mano.
    capture: Option<Capture>,
    /// Pulsaron «Reelegir» en este fotograma.
    reselect_requested: bool,
    /// Deshacer y rehacer de la pestaña Meridiano.
    meridian_history: meridian::History,
    beta_history: blade_beta::BetaHistory,
    /// Estado de la interfaz «Craft» (solo se usa con `HMF_UI=craft`).
    craft: craft::State,
    /// Comandos ejecutados, para deshacer y rehacer.
    journal: commands::Journal,
    /// Preferencias persistentes de la ventana.
    prefs: prefs::Prefs,
    /// `HMF_INSPECT=ruta.json`: volcado del estado de la ventana.
    inspect: Option<std::path::PathBuf>,
    /// Ya se escribió el volcado de `HMF_INSPECT`.
    inspected: bool,
    /// Autoguardado disponible para recuperar al arrancar.
    recovery: Option<std::path::PathBuf>,
    /// Momento del último autoguardado.
    last_autosave: std::time::Instant,
}

/// `HMF_SCREENSHOT=ruta.ppm` (y opcionalmente `HMF_TAB=point|main|meridian|blade|plan|performance`)
/// guarda la ventana en PPM tras unos fotogramas y cierra la aplicación.
struct Capture {
    path: std::path::PathBuf,
    frames: u32,
    done: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl App {
    fn new(prefs: prefs::Prefs) -> Self {
        let mut app = Self {
            session: Session::default(),
            outcome: None,
            errors: FieldErrors::new(),
            selected: "d2",
            step: if craft::enabled() && std::env::var_os("HMF_TAB").is_none() {
                Step::Point
            } else {
                steps::step_from_env(std::env::var("HMF_TAB").ok().as_deref())
            },
            registry: Registry::all(),
            capture: std::env::var_os("HMF_SCREENSHOT")
                .or_else(|| std::env::var_os("HMF_CAPTURE"))
                .map(|path| Capture {
                    path: path.into(),
                    frames: 0,
                    done: Default::default(),
                }),
            reselect_requested: false,
            meridian_history: meridian::History::default(),
            beta_history: blade_beta::BetaHistory::default(),
            craft: craft::State::default(),
            journal: commands::Journal::default(),
            prefs,
            inspect: std::env::var_os("HMF_INSPECT").map(Into::into),
            inspected: false,
            recovery: prefs::recovery_path().filter(|path| {
                std::fs::metadata(path)
                    .map(|metadata| metadata.len() > 0)
                    .unwrap_or(false)
            }),
            last_autosave: std::time::Instant::now(),
        };
        app.craft.show_browser = app.prefs.show_browser;
        app.craft.show_inspector = app.prefs.show_inspector;
        app.craft.details = app.prefs.details;
        app.craft.units = app.prefs.units.clone();
        app.craft.tab = catalogue::Tab::from_id(&app.prefs.tab)
            .unwrap_or_else(|| catalogue::Tab::from_step(app.step));
        if let Ok(name) = std::env::var("HMF_TAB") {
            if let Some(tab) = catalogue::Tab::from_id(&name) {
                app.craft.tab = tab;
                if let Some(step) = tab.step() {
                    app.step = step;
                }
            } else {
                app.craft.tab = catalogue::Tab::from_step(app.step);
            }
        } else if let Some(step) = app.craft.tab.step() {
            app.step = step;
        }
        if std::env::var_os("HMF_PALETTE").is_some() {
            app.craft.palette_open = true;
            app.craft.palette_focus = true;
        }
        if std::env::var_os("HMF_SETTINGS").is_some() {
            app.craft.settings_open = true;
        }
        if let Ok(step) = std::env::var("HMF_WIZARD") {
            app.craft.wizard_open = true;
            app.craft.wizard_step = step.parse().unwrap_or(1);
            app.craft.home = false;
        }
        if std::env::var_os("HMF_REPORT").is_some() {
            app.craft.report_open = true;
            app.craft.home = false;
        }
        if std::env::var_os("HMF_DIAGNOSTICS").is_some() {
            app.craft.diagnostics_open = true;
            app.craft.home = false;
        }
        // Solo para las capturas: `HMF_MERIDIAN="hub_diameter=0 mm;edge_hub=0.4"`.
        if let Ok(text) = std::env::var("HMF_MERIDIAN") {
            let boxes = &mut app.session.inputs.meridian;
            for pair in text.split(';') {
                match pair.split_once('=') {
                    Some(("hub_diameter", value)) => boxes.hub_diameter = value.trim().into(),
                    Some(("edge_shroud", value)) => boxes.edge_shroud = value.trim().into(),
                    Some(("edge_hub", value)) => boxes.edge_hub = value.trim().into(),
                    Some(("edge_extent", value)) => boxes.edge_extent = value.trim().into(),
                    Some(("edge_extent_delta", value)) => {
                        boxes.edge_extent_delta = value.trim().into()
                    }
                    Some(("edge_p2_along", value)) => boxes.edge.p2_along = value.trim().into(),
                    Some(("edge_p2_offset", value)) => boxes.edge.p2_offset = value.trim().into(),
                    Some(("edge_start_angle", value)) => {
                        boxes.edge.start_angle_deg = value.trim().into();
                    }
                    Some(("edge_start_length", value)) => {
                        boxes.edge.start_length = value.trim().into();
                    }
                    Some(("edge_end_angle", value)) => {
                        boxes.edge.end_angle_deg = value.trim().into()
                    }
                    Some(("edge_end_length", value)) => boxes.edge.end_length = value.trim().into(),
                    _ => eprintln!("HMF_MERIDIAN: no entiendo `{pair}`"),
                }
            }
        }
        blade_beta::seed_from_env(&mut app.session.inputs);
        app.recompute();
        if std::env::var_os("HMF_DEMO").is_some() {
            let _ = commands::execute(
                &mut app,
                "input.set",
                serde_json::json!({ "field": "q", "value": "120 m3/h" }),
            );
            let _ = commands::execute(
                &mut app,
                "input.set",
                serde_json::json!({ "field": "h", "value": "45 m" }),
            );
            let _ = commands::execute(&mut app, "design.generate", serde_json::json!({}));
        }
        app
    }

    /// El diseño tarda milisegundos: se recalcula con cada cambio.
    fn recompute(&mut self) {
        self.recompute_passes(3);
    }

    /// `passes`: cuántas veces más se puede recalcular porque las cotas que
    /// mandan movieron algo. Lo normal es una; el tope evita dar vueltas.
    fn recompute_passes(&mut self, passes: u8) {
        match compute(&self.session.inputs, &self.session.basis) {
            Ok(outcome) => {
                // Las cotas que mandan siguen al perfil nuevo aunque la pestaña
                // Meridiano esté cerrada. Los nodos libres no entran en el
                // cálculo, pero `outcome.inputs` tiene que coincidir.
                let before = self.session.inputs.meridian.clone();
                if passes > 0
                    && meridian::enforce_constraints(&outcome, &mut self.session.inputs.meridian)
                {
                    // Consecuencia del cambio que ya anotó el deshacer.
                    self.meridian_history
                        .amend(&before, &self.session.inputs.meridian);
                    return self.recompute_passes(passes - 1);
                }
                self.outcome = Some(outcome);
                self.errors.clear();
            }
            Err(errors) => self.errors = errors,
        }
    }

    /// Recuerda el proyecto en la lista de recientes y guarda la preferencia.
    fn remember_recent(&mut self, path: &std::path::Path) {
        self.prefs.remember_recent(path);
        self.prefs.save();
    }

    /// Borra el autoguardado cuando el trabajo ya está a salvo.
    fn clear_recovery(&mut self) {
        if let Some(path) = prefs::recovery_path() {
            let _ = std::fs::remove_file(path);
        }
        self.recovery = None;
    }

    /// Autoguarda cada 30 s si hay cambios. No toca el `.hmf` ni el estado.
    fn autosave_if_due(&mut self) {
        if std::env::var_os("HMF_SCREENSHOT").is_some()
            || std::env::var_os("HMF_CAPTURE").is_some()
            || std::env::var_os("HMF_INSPECT").is_some()
        {
            return;
        }
        if !self.session.dirty || self.last_autosave.elapsed() < std::time::Duration::from_secs(30)
        {
            return;
        }
        self.last_autosave = std::time::Instant::now();
        let Some(path) = prefs::recovery_path() else {
            return;
        };
        let name = self.session.project_name();
        let Ok(built) = build_project(
            &self.session.inputs,
            &self.session.basis,
            self.session.project.as_ref(),
            &name,
        ) else {
            return;
        };
        if built.project.save(&path).is_ok() {
            self.recovery = Some(path);
        }
    }

    /// Los resultados mostrados no corresponden a las entradas actuales.
    fn stale(&self) -> bool {
        self.outcome
            .as_ref()
            .is_some_and(|outcome| outcome.inputs != self.session.inputs)
    }

    /// `HMF_INSPECT=ruta.json`: escribe una vez el estado de la ventana, para
    /// pruebas y para que un agente sepa qué está mirando.
    fn inspect_if_requested(&mut self) {
        if self.inspected {
            return;
        }
        let Some(path) = self.inspect.clone() else {
            return;
        };
        let tab = self.craft.tab;
        let value = serde_json::json!({
            "ui": if craft::enabled() { "craft" } else { "classic" },
            "step": self.step.id(),
            "step_title": self.step.title(),
            "tab": tab.id(),
            "tab_label": tab.label(),
            "units": self.craft.units,
            "home": self.craft.home,
            "browser": self.craft.show_browser,
            "inspector": self.craft.show_inspector,
            "palette": self.craft.palette_open,
            "settings": self.craft.settings_open,
            "report": self.craft.report_open,
            "diagnostics": self.craft.diagnostics_open,
            "outcome": self.outcome.is_some(),
            "journal": self.journal.len(),
            "undo": self.journal.can_undo(),
            "redo": self.journal.can_redo(),
        });
        if let Ok(text) = serde_json::to_string_pretty(&value)
            && let Err(error) = std::fs::write(&path, text)
        {
            eprintln!(
                "HMF_INSPECT: no se pudo escribir {}: {error}",
                path.display()
            );
        }
        self.inspected = true;
    }
}

impl App {
    /// Los atajos de deshacer/rehacer de la interfaz clásica, que antes
    /// vivían dentro de las vistas de Meridiano y Álabe.
    fn classic_shortcuts(&mut self, ui: &egui::Ui) {
        if !matches!(self.step, Step::Meridian | Step::Blade)
            || ui.ctx().egui_wants_keyboard_input()
        {
            return;
        }
        let (undo, redo) = ui.ctx().input_mut(|input| {
            let redo = input.consume_shortcut(&egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                egui::Key::Z,
            )) || input.consume_shortcut(&egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND,
                egui::Key::Y,
            ));
            let undo = input.consume_shortcut(&egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND,
                egui::Key::Z,
            ));
            (undo, redo)
        });
        if !undo && !redo {
            return;
        }
        let mut histories = crate::ribbon::Histories {
            meridian: &mut self.meridian_history,
            beta: &mut self.beta_history,
        };
        let changed = if undo {
            crate::ribbon::undo_step(self.step, &mut self.session.inputs, &mut histories)
        } else {
            crate::ribbon::redo_step(self.step, &mut self.session.inputs, &mut histories)
        };
        if changed {
            self.session.edited();
            self.recompute();
        }
    }

    /// Los avisos que valen ahora: los del archivo abierto sustituyen a los de
    /// `compute` hasta que cambia una caja, igual que en el panel de avisos.
    fn step_diagnostics(&self) -> Option<&[hm_core::Diagnostic]> {
        let outcome = self.outcome.as_ref()?;
        Some(
            self.session
                .opened_diagnostics
                .as_deref()
                .unwrap_or(&outcome.diagnostics),
        )
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if let Some(capture) = &mut self.capture {
            capture_step(ui.ctx(), capture);
        }
        self.autosave_if_due();
        if craft::enabled() {
            craft::ui(self, ui);
            if let Some(title) = self.session.title_change() {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Title(title));
            }
            self.inspect_if_requested();
            return;
        }
        self.classic_shortcuts(ui);
        top_bar(ui, self);
        // Después de la barra: un archivo recién abierto cambia el título ya.
        if let Some(title) = self.session.title_change() {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
        step_panel(ui, self);
        inspector_panel(ui, self);
        diagnostics_panel(ui, self);
        let mut meridian_edited = false;
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading(self.step.title());
            ui.separator();
            // Las entradas se corrigen aunque no haya resultado.
            if self.step == Step::Point {
                point_view(ui, self);
                return;
            }
            let Some(outcome) = &self.outcome else {
                ui.label("Sin diseño todavía: corrige las entradas.");
                return;
            };
            match self.step {
                Step::Point => {}
                Step::Main => {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        summary(ui, outcome, &mut self.selected);
                    });
                }
                Step::Performance => curves(ui, outcome),
                Step::Blade => {
                    if blade_beta::blade_beta_view(
                        ui,
                        outcome,
                        &mut self.session.inputs,
                        &mut self.beta_history,
                    ) {
                        meridian_edited = true;
                    }
                }
                Step::Plan => plan_view(ui, outcome),
                Step::Meridian => {
                    if meridian_view(
                        ui,
                        outcome,
                        &mut self.session.inputs.meridian,
                        &mut self.meridian_history,
                    ) {
                        meridian_edited = true;
                    }
                }
            }
        });
        // Fuera del panel, que tiene prestado el resultado: sin recalcular,
        // la barra diría «entradas inválidas» tras cada edición del meridiano.
        if meridian_edited {
            self.session.edited();
            self.recompute();
        }
        self.inspect_if_requested();
    }
}

fn capture_step(ctx: &egui::Context, capture: &mut Capture) {
    capture.frames += 1;
    ctx.request_repaint();
    if capture.frames == 5 {
        let path = capture.path.clone();
        let done = capture.done.clone();
        let callback = egui::ScreenshotCallback::new(move |image| {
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
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(callback));
    }
    if capture.done.load(std::sync::atomic::Ordering::SeqCst) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}
