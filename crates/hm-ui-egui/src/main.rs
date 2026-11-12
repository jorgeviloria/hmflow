//! Ventana de HidroMac Flow con egui: abre, edita el punto, guarda y exporta.
//!
//! Vive en su propio workspace, con su job `ui-egui` en el CI.
//! Ejecutar con `cargo run --manifest-path crates/hm-ui-egui/Cargo.toml`.

mod bar;
mod blade_beta;
mod blade_development;
mod blade_edges;
mod blade_inlet;
mod blade_thickness;
mod curves;
mod diagnostics;
mod dialogs;
mod fonts;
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
mod session;
mod settings;
mod settings_modal;
// Se estrena en la Tarea 3 (workspace); hasta entonces solo lo prueban los tests.
#[allow(dead_code)]
mod steps;
mod summary;
mod symbols;
mod theme;
mod view3d;
// Se estrena en la Tarea 6 (carril); hasta entonces solo lo prueban los tests.
#[allow(dead_code)]
mod workspace;

use eframe::egui;
use hm_formula::Registry;

use model::{FieldErrors, Outcome, compute};
use session::Session;

use bar::top_bar;
use curves::curves;
use diagnostics::diagnostics_panel;
use inputs::inputs_panel;
use inspector::inspector_panel;
use meridian::meridian_view;
use plan::plan_view;
use summary::summary;

/// Ancho máximo de un panel lateral: una fracción de la ventana, para que el
/// centro conserve sitio en la ventana mínima (900 px) aunque la letra sea Grande.
fn panel_range(ctx: &egui::Context, fraction: f32) -> std::ops::RangeInclusive<f32> {
    const MIN: f32 = 180.0;
    MIN..=(ctx.content_rect().width() * fraction).max(MIN)
}

/// Ancho inicial de un panel lateral: el de siempre, sin pasar de su máximo.
fn panel_default(ctx: &egui::Context, wanted: f32, fraction: f32) -> f32 {
    wanted.min(*panel_range(ctx, fraction).end())
}

/// Tamaño de ventana pedido por `HMF_WINDOW=900x600` (solo para capturas).
fn window_from_env(value: Option<&str>) -> Option<[f32; 2]> {
    let (w, h) = value?.split_once('x')?;
    Some([w.trim().parse().ok()?, h.trim().parse().ok()?])
}

fn main() -> eframe::Result {
    let window = window_from_env(std::env::var("HMF_WINDOW").ok().as_deref());
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("HidroMac Flow")
            .with_inner_size(window.unwrap_or([1360.0, 860.0]))
            .with_min_inner_size([900.0, 600.0]),
        // El visor 3D dibuja con wgpu; se escribe aquí para que no dependa
        // del motor por defecto de eframe.
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        "HidroMac Flow",
        options,
        Box::new(|cc| {
            let (settings, settings_path) =
                settings::startup(egui::os::OperatingSystem::from_target_os(), &|k| {
                    std::env::var(k).ok()
                });
            settings.apply(&cc.egui_ctx);
            Ok(Box::new(App::new(cc, settings, settings_path)))
        }),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Summary,
    Curves,
    Geometry,
    Meridian,
    Model3d,
}

struct App {
    session: Session,
    outcome: Option<Outcome>,
    errors: FieldErrors,
    selected: &'static str,
    tab: Tab,
    registry: Registry,
    /// Captura de pantalla para revisar la interfaz sin abrirla a mano.
    capture: Option<Capture>,
    /// Pulsaron «Reelegir» en este fotograma.
    reselect_requested: bool,
    /// Deshacer y rehacer de la pestaña Meridiano.
    meridian_history: meridian::History,
    beta_history: blade_beta::BetaHistory,
    /// Visor 3D de la pestaña «Modelo 3D».
    view3d: view3d::View3d,
    /// Lo que elige el usuario (tipografía, de momento).
    settings: settings::Settings,
    /// Dónde se guarda `settings`; `None` en las capturas.
    settings_path: Option<std::path::PathBuf>,
    /// Por qué no se pudo guardar la última vez, para el modal (Tarea 8).
    settings_error: Option<String>,
    /// El modal de Configuración está abierto (`HMF_MODAL=settings` lo abre al
    /// arrancar, solo para capturas).
    settings_open: bool,
    /// Los modales provisionales de avisos y de fórmulas (los rehace E8).
    /// `HMF_MODAL=warnings|formulas` los abre al arrancar, para capturas.
    warnings_open: bool,
    formulas_open: bool,
    /// Paso abierto, pestaña por paso y marcas «por revisar». Aún no se pinta
    /// (Tarea 6 de E2).
    #[allow(dead_code)]
    workspace: workspace::Workspace,
}

/// `HMF_SCREENSHOT=ruta.ppm` (y opcionalmente `HMF_TAB=curves|geometry|meridian|model3d`)
/// guarda la ventana en PPM tras unos fotogramas y cierra la aplicación.
struct Capture {
    path: std::path::PathBuf,
    frames: u32,
    /// Fotograma en que se saca la captura: más tarde con el modal, que entra
    /// con un fundido.
    at_frame: u32,
    done: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl App {
    /// Aplica la configuración y, si hay ruta, la guarda. Si no se puede
    /// guardar, el cambio vale para la sesión y el motivo queda en
    /// `settings_error`.
    fn settings_changed(&mut self, ctx: &egui::Context) {
        self.settings.apply(ctx);
        self.settings_error = self
            .settings_path
            .as_deref()
            .and_then(|path| settings::save(path, &self.settings).err());
        if let Some(error) = &self.settings_error {
            eprintln!("{error}");
        }
    }

    fn new(
        cc: &eframe::CreationContext<'_>,
        settings: settings::Settings,
        settings_path: Option<std::path::PathBuf>,
    ) -> Self {
        let mut app = Self {
            session: Session::default(),
            outcome: None,
            errors: FieldErrors::new(),
            selected: "d2",
            tab: match std::env::var("HMF_TAB").as_deref() {
                Ok("curves") => Tab::Curves,
                Ok("geometry") => Tab::Geometry,
                Ok("meridian") => Tab::Meridian,
                Ok("model3d") => Tab::Model3d,
                _ => Tab::Summary,
            },
            registry: Registry::all(),
            capture: std::env::var_os("HMF_SCREENSHOT").map(|path| Capture {
                path: path.into(),
                frames: 0,
                at_frame: if std::env::var_os("HMF_MODAL").is_some() {
                    60
                } else {
                    5
                },
                done: Default::default(),
            }),
            reselect_requested: false,
            meridian_history: meridian::History::default(),
            beta_history: blade_beta::BetaHistory::default(),
            view3d: view3d::View3d::new(cc.wgpu_render_state.as_ref()),
            settings,
            settings_path,
            settings_error: None,
            settings_open: std::env::var("HMF_MODAL").as_deref() == Ok("settings"),
            warnings_open: std::env::var("HMF_MODAL").as_deref() == Ok("warnings"),
            formulas_open: std::env::var("HMF_MODAL").as_deref() == Ok("formulas"),
            workspace: workspace::Workspace::new(steps::start_from_env(
                std::env::var("HMF_STEP").ok().as_deref(),
                std::env::var("HMF_TAB").ok().as_deref(),
                std::env::var("HMF_VIEW").ok().as_deref(),
            )),
        };
        // Solo para las capturas: `HMF_MERIDIAN="hub_diameter=0 mm;edge_hub=0.4"`.
        if let Ok(text) = std::env::var("HMF_MERIDIAN") {
            let boxes = &mut app.session.inputs.meridian;
            for pair in text.split(';') {
                match pair.split_once('=') {
                    Some(("hub_diameter", value)) => boxes.hub_diameter = value.trim().into(),
                    Some(("edge_shroud", value)) => boxes.edge_shroud = value.trim().into(),
                    Some(("edge_hub", value)) => boxes.edge_hub = value.trim().into(),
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
        // Solo para las capturas: `HMF_PANEL3D=1` abre el visor 3D lateral.
        if std::env::var_os("HMF_PANEL3D").is_some() {
            app.view3d.panel_open = true;
        }
        blade_beta::seed_from_env(&mut app.session.inputs);
        // Solo para las capturas: `HMF_CHART=beta|thickness|profile`.
        if let Some(chart) =
            blade_development::BladeChart::from_env(std::env::var("HMF_CHART").ok().as_deref())
        {
            chart.store(&cc.egui_ctx);
        }
        app.recompute();
        // Solo para las capturas: `HMF_LEADING=blunt|ellipse|wedge`. Necesita el
        // espesor del diseño, así que va después del primer cálculo.
        if let Some(outcome) = app.outcome.as_ref()
            && blade_beta::seed_leading(&mut app.session.inputs, outcome)
        {
            app.recompute();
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

    /// Los resultados mostrados no corresponden a las entradas actuales.
    fn stale(&self) -> bool {
        self.outcome
            .as_ref()
            .is_some_and(|outcome| outcome.inputs != self.session.inputs)
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if let Some(capture) = &mut self.capture {
            capture_step(ui.ctx(), capture);
        }
        top_bar(ui, self);
        // Después de la barra: un archivo recién abierto cambia el título ya.
        if let Some(title) = self.session.title_change() {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
        inputs_panel(ui, self);
        inspector_panel(ui, self);
        diagnostics_panel(ui, self);
        let mut meridian_edited = false;
        egui::CentralPanel::default().show(ui, |ui| {
            tab_row(ui, &mut self.tab, &mut self.view3d.panel_open);
            ui.separator();
            let Some(outcome) = &self.outcome else {
                ui.label("Sin diseño todavía: corrige las entradas.");
                return;
            };
            let side_panel =
                self.view3d.panel_open && matches!(self.tab, Tab::Geometry | Tab::Meridian);
            if side_panel || self.tab == Tab::Model3d {
                let dragging = ui.input(|input| input.pointer.primary_down());
                self.view3d.sync(outcome, dragging);
            }
            let mut free = ui.available_rect_before_wrap();
            if side_panel {
                let panel = egui::Panel::right("view3d_panel")
                    .resizable(true)
                    .default_size(view3d::PANEL_DEFAULT_WIDTH)
                    .show(ui, |ui| self.view3d.show(ui));
                free.max.x = free.max.x.min(panel.response.rect.min.x);
            }
            // Un hijo con lo que deja libre el panel, recortado: una vista con
            // ancho mínimo mayor que el hueco se corta en vez de pintar encima
            // del panel; el divisor del panel deja ensancharla.
            let clip = ui.clip_rect().intersect(free);
            ui.scope_builder(egui::UiBuilder::new().max_rect(free), |ui| {
                ui.set_clip_rect(clip);
                match self.tab {
                    Tab::Summary => {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            summary(ui, outcome, &mut self.selected);
                        });
                    }
                    Tab::Curves => curves(ui, outcome),
                    Tab::Geometry => {
                        if blade_beta::blade_beta_view(
                            ui,
                            outcome,
                            &mut self.session.inputs,
                            &mut self.beta_history,
                            // Hasta el carril (Tarea 6), Geometría las ofrece todas.
                            &blade_development::BladeChart::EVERY,
                        ) {
                            meridian_edited = true;
                        }
                        plan_view(ui, outcome);
                    }
                    Tab::Meridian => {
                        if meridian_view(
                            ui,
                            outcome,
                            &mut self.session.inputs.meridian,
                            &mut self.meridian_history,
                        ) {
                            meridian_edited = true;
                        }
                    }
                    Tab::Model3d => self.view3d.show(ui),
                }
            });
        });
        // Fuera del panel, que tiene prestado el resultado: sin recalcular,
        // la barra diría «entradas inválidas» tras cada edición del meridiano.
        if meridian_edited {
            self.session.edited();
            self.recompute();
        }
        if self.warnings_open && dialogs::warnings_modal(ui.ctx(), self) {
            self.warnings_open = false;
        }
        if self.formulas_open && dialogs::formulas_modal(ui.ctx(), self) {
            self.formulas_open = false;
        }
        if self.settings_open {
            let ctx = ui.ctx().clone();
            let outcome = settings_modal::settings_modal(
                &ctx,
                &mut self.settings,
                self.settings_error.as_deref(),
            );
            // Solo al cambiar: reinstalar las fuentes rehace el atlas de texto.
            if outcome.changed {
                self.settings_changed(&ctx);
            }
            if outcome.close {
                self.settings_open = false;
            }
        }
    }
}

/// Las cinco pestañas y el botón del visor. Con sitio, el botón va a la
/// derecha; si no cabe todo, las pestañas pasan a una segunda línea.
fn tab_row(ui: &mut egui::Ui, tab: &mut Tab, panel_open: &mut bool) {
    const WIDE: f32 = 620.0;
    let wide = ui.available_width() >= WIDE;
    let tabs = |ui: &mut egui::Ui, tab: &mut Tab, panel_open: &mut bool| {
        ui.selectable_value(tab, Tab::Summary, "Resumen");
        ui.selectable_value(tab, Tab::Curves, "Curvas");
        ui.selectable_value(tab, Tab::Geometry, "Geometría");
        ui.selectable_value(tab, Tab::Meridian, "Meridiano");
        ui.selectable_value(tab, Tab::Model3d, "Modelo 3D");
        if matches!(*tab, Tab::Geometry | Tab::Meridian) {
            let toggle = |ui: &mut egui::Ui, panel_open: &mut bool| {
                ui.toggle_value(panel_open, "3D")
                    .on_hover_text("Visor 3D en un panel a la derecha");
            };
            if wide {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    toggle(ui, panel_open);
                });
            } else {
                toggle(ui, panel_open);
            }
        }
    };
    if wide {
        ui.horizontal(|ui| tabs(ui, tab, panel_open));
    } else {
        ui.horizontal_wrapped(|ui| tabs(ui, tab, panel_open));
    }
}

fn capture_step(ctx: &egui::Context, capture: &mut Capture) {
    capture.frames += 1;
    ctx.request_repaint();
    if capture.frames == capture.at_frame {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_env_parses() {
        assert_eq!(window_from_env(Some("900x600")), Some([900.0, 600.0]));
        assert_eq!(window_from_env(Some("900")), None);
        assert_eq!(window_from_env(None), None);
        assert_eq!(window_from_env(Some("")), None);
    }
}
