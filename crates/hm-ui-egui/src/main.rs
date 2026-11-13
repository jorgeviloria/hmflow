//! Ventana de hmflow con egui: abre, edita el punto, guarda y exporta.
//!
//! Vive en su propio workspace, con su job `ui-egui` en el CI.
//! Ejecutar con `cargo run --manifest-path crates/hm-ui-egui/Cargo.toml`.

mod bar;
mod bar_results;
mod blade_beta;
mod blade_development;
mod blade_edges;
mod blade_inlet;
mod blade_modals;
mod blade_thickness;
mod blade_tools;
mod chart;
mod chart_export;
mod chart_geom;
mod curves;
mod diagnostics;
mod dialogs;
mod fonts;
mod formulas;
mod icons;
mod inputs;
mod meridian;
mod meridian_arc;
mod meridian_constraints;
mod meridian_cotas;
mod meridian_cotas_modal;
mod meridian_fillet;
mod meridian_segments;
mod model;
mod plan;
mod report_doc;
mod report_html;
mod report_modals;
mod report_preview;
mod session;
mod settings;
mod settings_modal;
mod status_bar;
mod step_rail;
mod steps;
mod summary;
mod symbols;
mod theme;
mod unit_field;
mod view3d;
mod warnings;
mod workspace;

use eframe::egui;
use hm_formula::Registry;

use model::{FieldErrors, Outcome, compute};
use session::Session;

use bar::top_bar;
use curves::curves;
use meridian::meridian_view;
use plan::plan_view;
use steps::Pane;
use summary::summary;

/// Tamaño de ventana pedido por `HMF_WINDOW=900x600` (solo para capturas).
fn window_from_env(value: Option<&str>) -> Option<[f32; 2]> {
    let (w, h) = value?.split_once('x')?;
    Some([w.trim().parse().ok()?, h.trim().parse().ok()?])
}

fn main() -> eframe::Result {
    let window = window_from_env(std::env::var("HMF_WINDOW").ok().as_deref());
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("hmflow")
            .with_inner_size(window.unwrap_or([1360.0, 860.0]))
            .with_min_inner_size([900.0, 600.0]),
        // El visor 3D dibuja con wgpu; se escribe aquí para que no dependa
        // del motor por defecto de eframe.
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        "hmflow",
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

struct App {
    session: Session,
    outcome: Option<Outcome>,
    errors: FieldErrors,
    selected: &'static str,
    registry: Registry,
    /// Captura de pantalla para revisar la interfaz sin abrirla a mano.
    capture: Option<Capture>,
    /// Pulsaron «Reelegir» en este fotograma.
    reselect_requested: bool,
    /// Deshacer y rehacer de la pestaña Meridiano.
    meridian_history: meridian::History,
    /// El modal «Editar cotas» del meridiano, mientras está abierto.
    cotas_modal: Option<meridian_cotas_modal::Draft>,
    /// El modal abierto de los pasos del álabe (`HMF_MODAL=shape` lo abre al
    /// arrancar, para capturas).
    blade_modal: Option<blade_modals::BladeModal>,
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
    warnings_state: warnings::State,
    formulas_open: bool,
    formulas_state: formulas::State,
    /// Paso abierto, pestaña por paso y marcas «por revisar».
    workspace: workspace::Workspace,
    /// La hoja del paso 8: secciones elegidas y página abierta (`HMF_PAGE`).
    report: report_preview::State,
    /// El modal del reporte abierto (`HMF_MODAL=sections|export` lo abre al
    /// arrancar, solo para capturas).
    report_modal: Option<report_modals::Modal>,
}

/// `HMF_SCREENSHOT=ruta.ppm` guarda la ventana en PPM tras unos fotogramas y
/// cierra la aplicación. Qué se ve lo eligen `HMF_STEP=1..8` y
/// `HMF_VIEW=data|values|meridian|beta|planform|thickness|model3d|curves|preview`
/// (`HMF_TAB` sigue valiendo con los nombres de las pestañas antiguas) y
/// `HMF_MODAL=settings|warnings|formulas|shape` abre un modal.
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
            registry: Registry::all(),
            capture: std::env::var_os("HMF_SCREENSHOT").map(|path| Capture {
                path: path.into(),
                frames: 0,
                at_frame: if std::env::var_os("HMF_MODAL").is_some()
                    || std::env::var_os("HMF_COTAS").is_some()
                    || std::env::var_os("HMF_GRAFICA").is_some()
                {
                    60
                } else {
                    5
                },
                done: Default::default(),
            }),
            reselect_requested: false,
            meridian_history: meridian::History::default(),
            cotas_modal: None,
            blade_modal: blade_modals::BladeModal::from_env(
                std::env::var("HMF_MODAL").ok().as_deref(),
            ),
            beta_history: blade_beta::BetaHistory::default(),
            view3d: view3d::View3d::new(cc.wgpu_render_state.as_ref()),
            settings,
            settings_path,
            settings_error: None,
            settings_open: std::env::var("HMF_MODAL").as_deref() == Ok("settings"),
            warnings_open: std::env::var("HMF_MODAL").as_deref() == Ok("warnings"),
            warnings_state: warnings::State::from_env(std::env::var("HMF_AVISOS").ok().as_deref()),
            formulas_state: formulas::State::from_env(
                std::env::var("HMF_FORMULA").ok().as_deref(),
                std::env::var("HMF_BUSCAR").ok().as_deref(),
            ),
            formulas_open: std::env::var("HMF_MODAL").as_deref() == Ok("formulas"),
            workspace: workspace::Workspace::new(steps::with_chart(
                steps::start_from_env(
                    std::env::var("HMF_STEP").ok().as_deref(),
                    std::env::var("HMF_TAB").ok().as_deref(),
                    std::env::var("HMF_VIEW").ok().as_deref(),
                ),
                std::env::var("HMF_VIEW").ok().as_deref(),
                std::env::var("HMF_CHART").ok().as_deref(),
            )),
            report: report_preview::State::from_env(std::env::var("HMF_PAGE").ok().as_deref()),
            report_modal: report_modals::Modal::from_env(
                std::env::var("HMF_MODAL").ok().as_deref(),
            ),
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
        // Solo para las capturas: `HMF_COTAS=entrada|borde|cubo|tapa` abre el
        // modal «Editar cotas» en esa pestaña.
        if let Ok(key) = std::env::var("HMF_COTAS") {
            match meridian_cotas::Group::ALL
                .into_iter()
                .find(|g| g.key() == key)
            {
                Some(group) => {
                    app.cotas_modal = Some(meridian_cotas_modal::Draft::open(
                        &app.session.inputs.meridian,
                        group,
                    ));
                }
                None => eprintln!("HMF_COTAS: no entiendo `{key}`"),
            }
        }
        // Solo para las capturas: `HMF_PANEL3D=1` abre el visor 3D lateral.
        if std::env::var_os("HMF_PANEL3D").is_some() {
            app.view3d.panel_open = true;
        }
        // Solo para las capturas: `HMF_VISOR=pieces` despliega la lista de piezas.
        if std::env::var("HMF_VISOR").as_deref() == Ok("pieces") {
            app.view3d.pieces_open = true;
        }
        // Solo para las capturas: `HMF_VISOR=window` abre el visor en su ventana.
        if std::env::var("HMF_VISOR").as_deref() == Ok("window") && app.view3d.window_available() {
            app.view3d.pop_out();
        }
        // Solo para las capturas: `HMF_VISOR=image:<ruta>` guarda la imagen del
        // visor en esa ruta, sin diálogo, y no cierra la aplicación.
        if let Some(path) = std::env::var("HMF_VISOR")
            .ok()
            .and_then(|value| value.strip_prefix("image:").map(std::path::PathBuf::from))
        {
            app.view3d.demo_image(path);
        }
        // Solo para las capturas: `HMF_VISOR=cut:<grados>` o `cutz:<mm>` deja el
        // visor cortando con ese plano.
        if let Ok(value) = std::env::var("HMF_VISOR") {
            if let Some(angle) = value.strip_prefix("cut:").and_then(|v| v.parse().ok()) {
                app.view3d.demo_cut(view3d::clip::Clip {
                    angle_deg: angle,
                    ..Default::default()
                });
            } else if let Some(z) = value.strip_prefix("cutz:").and_then(|v| v.parse().ok()) {
                app.view3d.demo_cut(view3d::clip::Clip {
                    mode: view3d::clip::ClipMode::Axial,
                    z_mm: z,
                    ..Default::default()
                });
            }
        }
        // Solo para las capturas: `HMF_VISOR=measure` deja el visor midiendo, con
        // dos puntos marcados en la superficie.
        if std::env::var("HMF_VISOR").as_deref() == Ok("measure") {
            app.view3d.demo_measure = true;
        }
        // Solo para las capturas: `HMF_GRAFICA=0|1|2` abre esa gráfica del canal
        // en su modal.
        if let Some(index) = std::env::var("HMF_GRAFICA")
            .ok()
            .and_then(|value| value.parse::<u8>().ok())
        {
            cc.egui_ctx
                .data_mut(|data| data.insert_temp(meridian::open_graph_id(), index));
        }
        // Solo para las capturas: `HMF_VISOR=view:suction|hub|lateral|back|top|bottom`.
        if let Some(name) = std::env::var("HMF_VISOR")
            .ok()
            .and_then(|value| value.strip_prefix("view:").map(str::to_owned))
        {
            app.view3d.look(name.as_str());
        }
        blade_beta::seed_from_env(&mut app.session.inputs);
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

    /// Una edición del usuario: el diseño queda sin guardar y los pasos
    /// posteriores al abierto, que ya estaban hechos, quedan por revisar.
    fn note_edit(&mut self) {
        self.session.edited();
        let health = steps::Step::ALL.map(|step| step_rail::health(self, step));
        self.workspace.edited(&|step| health[step.number() - 1]);
    }

    /// Un fotograma del modal «Secciones» o «Exportar» del paso 8.
    fn report_modal_frame(&mut self, ctx: &egui::Context, modal: report_modals::Modal) {
        match modal {
            report_modals::Modal::Sections => {
                if report_modals::sections_modal(ctx, &mut self.report.selection) {
                    self.report_modal = None;
                }
            }
            report_modals::Modal::Export => {
                let availability =
                    report_modals::Availability::of(self.report_design(), &self.report.selection);
                let project = self.session.project_name();
                let (close, asked) = report_modals::export_modal(ctx, availability, &project);
                if let Some(format) = asked {
                    let prefs = settings::UnitPrefs::current(ctx);
                    let design = self.report_design();
                    let doc = report_preview::build_doc(
                        self.outcome.as_ref().filter(|_| design.reason().is_none()),
                        &self.report.selection,
                        &project,
                        &self.registry,
                        &prefs,
                    );
                    report_modals::choose_and_export(&mut self.session, doc.as_ref(), format);
                    self.report_modal = None;
                } else if close {
                    self.report_modal = None;
                }
            }
        }
    }

    /// Si el diseño en memoria sirve para el reporte: tras un cálculo fallido se
    /// conserva el resultado anterior, pero ya no corresponde a las entradas.
    fn report_design(&self) -> report_modals::Design {
        report_modals::Design::of(
            self.outcome.is_some(),
            !self.errors.is_empty() || self.stale(),
        )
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
        status_bar::show(ui, self);
        match step_rail::rail(ui, self) {
            Some(step_rail::RailAction::Step(step)) => self.workspace.select_step(step),
            Some(step_rail::RailAction::Pane(pane)) => self.workspace.select_pane(pane),
            Some(step_rail::RailAction::ToggleSide) => {
                self.view3d.panel_open = !self.view3d.panel_open;
            }
            None => {}
        }
        // El visor en su ventana aparte se sincroniza siempre: se ve aunque la
        // pestaña activa sea otra.
        if self.view3d.placement() == view3d::window::Placement::Window
            && let Some(outcome) = &self.outcome
        {
            let dragging = ui.input(|input| input.pointer.primary_down());
            self.view3d.sync(outcome, dragging);
        }
        let mut meridian_edited = false;
        let mut goto_readings = false;
        egui::CentralPanel::default().show(ui, |ui| {
            let step = self.workspace.step();
            // Mientras se guarda la imagen del visor, un fotograma va sin la píldora.
            let hide_pill = self.view3d.hides_overlays();
            let side = step.side_3d().then_some(&mut self.view3d.panel_open);
            // Las pestañas flotan arriba y centradas sobre lo que deja libre el
            // panel lateral (el borde del fotograma anterior).
            let area = ui.max_rect();
            let edge_id = egui::Id::unique("pane_pill_edge");
            let edge: Option<f32> = ui.data(|data| data.get_temp(edge_id));
            let pill_area = egui::Rect::from_min_max(
                area.min,
                egui::pos2(edge.unwrap_or(area.max.x).min(area.max.x), area.max.y),
            );
            // La píldora de pestañas solo flota sobre el visor 3D, para volver a
            // las demás vistas; en el resto no hay fila de pestañas: se cambian
            // desde el carril de pasos.
            let pane = self.workspace.pane();
            if pane == Pane::Model3d
                && !hide_pill
                && let Some(picked) = step_rail::pane_pill(ui, step, pane, side, pill_area)
            {
                self.workspace.select_pane(picked);
            }
            if pane != Pane::Model3d {
                // Sin píldora, su rectángulo del fotograma anterior no debe
                // seguir bloqueando clics en el visor del panel lateral.
                ui.data_mut(|data| data.remove::<egui::Rect>(step_rail::pill_id()));
            }
            // Los datos se escriben aunque no haya diseño: es donde se corrige.
            if pane == Pane::Data {
                inputs::inputs_body(ui, self);
                return;
            }
            if pane == Pane::Preview {
                let prefs = settings::UnitPrefs::current(ui.ctx());
                let design = self.report_design();
                let doc = report_preview::build_doc(
                    self.outcome.as_ref().filter(|_| design.reason().is_none()),
                    &self.report.selection,
                    &self.session.project_name(),
                    &self.registry,
                    &prefs,
                );
                let reason = report_preview::empty_text(design, self.report.selection.is_empty());
                // Con un modal encima, las teclas de página no son de la hoja.
                self.report.modal_open = self.report_modal.is_some()
                    || self.warnings_open
                    || self.formulas_open
                    || self.settings_open;
                if let Some(modal) = report_preview::show(
                    ui,
                    doc.as_ref(),
                    reason,
                    &mut self.report,
                    settings::ToolbarStyle::IconsAndText,
                ) {
                    self.report_modal = Some(modal);
                }
                return;
            }
            let Some(outcome) = &self.outcome else {
                ui.label("Sin diseño todavía: corrige las entradas.");
                return;
            };
            let side_panel = step.side_3d() && self.view3d.panel_open && pane != Pane::Model3d;
            let windowed = self.view3d.placement() == view3d::window::Placement::Window;
            // El visor solo se sincroniza cuando se ve (en su ventana ya se hizo).
            if (side_panel || pane == Pane::Model3d) && !windowed {
                let dragging = ui.input(|input| input.pointer.primary_down());
                self.view3d.sync(outcome, dragging);
            }
            let mut free = ui.available_rect_before_wrap();
            if side_panel {
                let panel = egui::Panel::right("view3d_panel")
                    .resizable(true)
                    .default_size(view3d::PANEL_DEFAULT_WIDTH)
                    .show(ui, |ui| {
                        if windowed {
                            view3d::window::placeholder(ui, &mut self.view3d, false);
                        } else {
                            self.view3d.show(ui);
                        }
                    });
                free.max.x = free.max.x.min(panel.response.rect.min.x);
            }
            ui.data_mut(|data| data.insert_temp(edge_id, free.max.x));
            // Un hijo con lo que deja libre el panel, recortado: una vista con
            // ancho mínimo mayor que el hueco se corta en vez de pintar encima
            // del panel; el divisor del panel deja ensancharla.
            let clip = ui.clip_rect().intersect(free);
            ui.scope_builder(egui::UiBuilder::new().max_rect(free), |ui| {
                ui.set_clip_rect(clip);
                match pane {
                    Pane::Data | Pane::Preview => {}
                    Pane::Values => {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            summary(ui, outcome, &mut self.selected);
                        });
                    }
                    Pane::Curves => curves(ui, outcome),
                    Pane::Beta | Pane::Thickness | Pane::Profile => {
                        if blade_beta::blade_beta_view(
                            ui,
                            outcome,
                            &mut self.session.inputs,
                            &mut self.beta_history,
                            blade_development::BladeChart::offered(pane),
                            &mut self.blade_modal,
                        ) {
                            meridian_edited = true;
                        }
                    }
                    Pane::Planform => plan_view(ui, outcome),
                    Pane::Meridian => {
                        let view = meridian_view(
                            ui,
                            outcome,
                            &mut self.session.inputs.meridian,
                            &mut self.meridian_history,
                            &mut self.cotas_modal,
                        );
                        meridian_edited |= view.edited;
                        goto_readings |= view.goto_readings;
                    }
                    Pane::Readings if step == steps::Step::Meridian => {
                        meridian::readings_view(ui, outcome, &self.session.inputs.meridian)
                    }
                    Pane::Readings => blade_beta::blade_readings_view(ui, outcome, step),
                    Pane::Model3d if windowed => {
                        view3d::window::placeholder(ui, &mut self.view3d, true);
                    }
                    Pane::Model3d => self.view3d.show(ui),
                }
            });
        });
        // La ventana aparte del visor: se pinta fuera del panel y, si el usuario
        // la cierra con su X, el visor vuelve a su pestaña.
        if self.view3d.placement() == view3d::window::Placement::Window {
            let ctx = ui.ctx().clone();
            view3d::window::show_window(&ctx, &mut self.view3d);
        }
        // Fuera del panel, que tiene prestado el resultado: sin recalcular,
        // la barra diría «entradas inválidas» tras cada edición del meridiano.
        if meridian_edited {
            self.note_edit();
            self.recompute();
        }
        if goto_readings {
            self.workspace.select_pane(Pane::Readings);
        }
        if self.warnings_open {
            let mut state = self.warnings_state;
            let outcome = {
                let content = diagnostics::content(self);
                warnings::warnings_modal(ui.ctx(), &content, &mut state)
            };
            self.warnings_state = state;
            warnings::apply(outcome, &mut self.workspace, &mut self.warnings_open);
            if !self.warnings_open {
                self.warnings_state = warnings::State::default();
            }
        }
        if self.formulas_open {
            let mut state = std::mem::take(&mut self.formulas_state);
            let close = formulas::formulas_modal(
                ui.ctx(),
                &self.registry,
                self.outcome.as_ref(),
                &mut state,
            );
            self.formulas_state = if close {
                self.formulas_open = false;
                formulas::State::default()
            } else {
                state
            };
        }
        if let Some(modal) = self.report_modal {
            self.report_modal_frame(ui.ctx(), modal);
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
        // Al final: lleva un paso la imagen de una gráfica, si se pidió.
        chart_export::advance(ui.ctx());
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
