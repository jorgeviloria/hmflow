//! Estado de la ventana: proyecto, formulario, modal y journal.

use std::path::PathBuf;

use hm_core::Diagnostic;
use hm_design::meridian::{ControlPoint, MeridionalModel};
use hm_design::plan::PlanModel;
use hm_engine::{DesignEdits, design_edits};

use crate::catalogue::{Tab, Workspace as WorkspaceTab};
use crate::design::{self, DesignPoint, PointForm};
use crate::project::{
    BladeCurves, Journal, MeridianForm, Workspace, normalized_blade_edits, pick_export, pick_open,
    pick_save,
};

/// Lo que espera a que el usuario decida si guarda.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Pending {
    Open,
    OpenPath(PathBuf),
    Sample(usize),
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DiagnosticFilter {
    All,
    Warnings,
    Errors,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GeometryTab {
    Meridian,
    Plan,
}

pub(crate) struct UiError {
    pub title: String,
    pub message: String,
    pub diagnostics: Vec<Diagnostic>,
}

impl UiError {
    pub(crate) fn message(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            message: message.into(),
            diagnostics: Vec::new(),
        }
    }

    pub(crate) fn with_diagnostics(
        title: impl Into<String>,
        message: impl Into<String>,
        diagnostics: Vec<Diagnostic>,
    ) -> Self {
        Self {
            title: title.into(),
            message: message.into(),
            diagnostics,
        }
    }
}

pub(crate) struct State {
    pub workspace: WorkspaceTab,
    pub tab: Tab,
    pub browser_open: bool,
    pub start: bool,
    pub command: String,
    pub status: Option<String>,

    pub project: Option<Workspace>,
    pub path: Option<PathBuf>,
    pub recents: Vec<PathBuf>,
    pub error: Option<UiError>,
    pub pending: Option<Pending>,
    pub allow_close: bool,
    pub last_action: String,

    pub form: Option<PointForm>,
    pub form_errors: Vec<String>,
    pub point_modal: bool,
    pub form_for_new: bool,
    pub impeller_open: bool,
    pub impeller_blades: String,
    pub impeller_beta: String,
    pub impeller_errors: Vec<String>,
    pub sketch_open: bool,
    pub sketch_zoom: f32,
    pub sketch_origin: [f32; 2],
    pub sketch_need_fit: bool,
    pub sketch_selected: Option<ControlPoint>,
    pub sketch_drag: Option<ControlPoint>,
    pub sketch_grid: bool,
    pub sketch_cursor: Option<[f64; 2]>,
    pub meridian_form: MeridianForm,
    pub meridian_errors: Vec<String>,
    pub meridian_preview: Option<MeridionalModel>,
    pub blade_open: bool,
    pub blade_edits: DesignEdits,
    pub blade_errors: Vec<String>,
    pub blade_preview: Option<BladeCurves>,
    pub results_open: bool,
    pub curves_open: bool,
    pub diagnostics_open: bool,
    pub diagnostic_filter: DiagnosticFilter,
    pub report_open: bool,
    pub report_points: usize,
    pub report_json: Option<String>,
    pub geometry_open: bool,
    pub geometry_tab: GeometryTab,
    pub meridian: Option<MeridionalModel>,
    pub plan: Option<PlanModel>,
    pub summary_open: bool,
    pub palette_open: bool,
    pub palette_query: String,
    pub palette_selected: usize,
    pub palette_focus: bool,
    pub show_impeller: bool,
    pub journal: Journal,
    pub mesh_generation: u64,

    next_revision: u64,
    saved_revision: Option<u64>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            workspace: WorkspaceTab::Diseno,
            tab: Tab::Punto,
            browser_open: true,
            start: true,
            command: String::new(),
            status: None,
            project: None,
            path: None,
            recents: Vec::new(),
            error: None,
            pending: None,
            allow_close: false,
            last_action: "Punto".to_string(),
            form: None,
            form_errors: Vec::new(),
            point_modal: false,
            form_for_new: false,
            impeller_open: false,
            impeller_blades: String::new(),
            impeller_beta: String::new(),
            impeller_errors: Vec::new(),
            sketch_open: false,
            sketch_zoom: 4.0,
            sketch_origin: [0.0, 0.0],
            sketch_need_fit: true,
            sketch_selected: None,
            sketch_drag: None,
            sketch_grid: true,
            sketch_cursor: None,
            meridian_form: MeridianForm::default(),
            meridian_errors: Vec::new(),
            meridian_preview: None,
            blade_open: false,
            blade_edits: DesignEdits::default(),
            blade_errors: Vec::new(),
            blade_preview: None,
            results_open: false,
            curves_open: false,
            diagnostics_open: false,
            diagnostic_filter: DiagnosticFilter::All,
            report_open: false,
            report_points: 21,
            report_json: None,
            geometry_open: false,
            geometry_tab: GeometryTab::Meridian,
            meridian: None,
            plan: None,
            summary_open: false,
            palette_open: false,
            palette_query: String::new(),
            palette_selected: 0,
            palette_focus: false,
            show_impeller: true,
            journal: Journal::default(),
            mesh_generation: 0,
            next_revision: 1,
            saved_revision: None,
        }
    }
}

impl State {
    pub(crate) fn select_workspace(&mut self, workspace: WorkspaceTab) {
        self.workspace = workspace;
        self.tab = workspace.first_tab();
    }

    pub(crate) fn select_tab(&mut self, tab: Tab) {
        self.tab = tab;
    }

    pub(crate) fn say(&mut self, text: impl Into<String>) {
        self.status = Some(text.into());
    }

    pub(crate) fn dirty(&self) -> bool {
        self.project.is_some() && self.saved_revision != Some(self.revision())
    }

    fn revision(&self) -> u64 {
        self.journal
            .current()
            .map_or(0, |snapshot| snapshot.revision)
    }

    pub(crate) fn load_recents(&mut self) {
        self.recents = crate::project::recents();
    }

    pub(crate) fn open_start(&mut self) {
        self.start = true;
        self.form = None;
        self.form_errors.clear();
        self.point_modal = false;
        self.form_for_new = false;
        self.dismiss_sheets();
    }

    fn dismiss_sheets(&mut self) {
        self.impeller_open = false;
        self.sketch_open = false;
        self.blade_open = false;
        self.results_open = false;
        self.curves_open = false;
        self.diagnostics_open = false;
        self.report_open = false;
        self.geometry_open = false;
        self.summary_open = false;
        self.palette_open = false;
        self.impeller_errors.clear();
    }

    pub(crate) fn open_palette(&mut self) {
        self.dismiss_sheets();
        self.palette_open = true;
        self.palette_query.clear();
        self.palette_selected = 0;
        self.palette_focus = true;
    }

    pub(crate) fn open_impeller(&mut self) {
        let Some(project) = &self.project else {
            self.open_new_project();
            return;
        };
        let edits = design_edits(&project.project);
        self.dismiss_sheets();
        self.point_modal = false;
        self.form = None;
        self.form_for_new = false;
        self.impeller_blades = edits.blade_count;
        self.impeller_beta = edits.beta2;
        self.impeller_errors.clear();
        self.impeller_open = true;
        self.start = false;
    }

    pub(crate) fn open_meridian_sketch(&mut self) {
        let Some(project) = &self.project else {
            self.open_new_project();
            return;
        };
        self.meridian_form = MeridianForm::from_project(&project.project);
        self.meridian_errors.clear();
        self.meridian_preview = None;
        self.dismiss_sheets();
        self.form = None;
        self.form_errors.clear();
        self.point_modal = false;
        self.form_for_new = false;
        self.sketch_open = true;
        self.sketch_need_fit = true;
        self.sketch_selected = None;
        self.sketch_drag = None;
        self.start = false;
        self.preview_meridian();
    }

    pub(crate) fn close_sketch(&mut self) {
        self.sketch_open = false;
        self.sketch_drag = None;
        self.sketch_selected = None;
    }

    pub(crate) fn preview_meridian(&mut self) {
        let Some(workspace) = &self.project else {
            return;
        };
        match workspace.meridian_preview(&self.meridian_form) {
            Ok(model) => {
                self.meridian_preview = Some(model);
                self.meridian_errors.clear();
            }
            Err(errors) => {
                // Se conserva la última vista válida para no borrar el croquis
                // mientras se teclea un valor intermedio.
                self.meridian_errors = errors;
            }
        }
    }

    pub(crate) fn apply_meridian(&mut self) -> bool {
        let Some(workspace) = &self.project else {
            return false;
        };
        match workspace.with_meridian(&self.meridian_form) {
            Ok(edited) => {
                self.install_edit(edited, "Meridiano");
                self.close_sketch();
                true
            }
            Err(errors) => {
                self.meridian_errors = errors;
                false
            }
        }
    }

    pub(crate) fn open_blade_editor(&mut self) {
        let Some(project) = &self.project else {
            self.open_new_project();
            return;
        };
        self.blade_edits = design_edits(&project.project);
        self.blade_errors.clear();
        self.blade_preview = None;
        self.dismiss_sheets();
        self.blade_open = true;
        self.start = false;
        self.preview_blade();
    }

    pub(crate) fn preview_blade(&mut self) {
        let Some(workspace) = &self.project else {
            return;
        };
        let edits = normalized_blade_edits(&self.blade_edits);
        match workspace.blade_preview(&edits) {
            Ok(curves) => {
                self.blade_preview = Some(curves);
                self.blade_errors.clear();
            }
            Err(errors) => {
                self.blade_preview = None;
                self.blade_errors = errors;
            }
        }
    }

    pub(crate) fn apply_blade(&mut self) -> bool {
        let Some(workspace) = &self.project else {
            return false;
        };
        let edits = normalized_blade_edits(&self.blade_edits);
        match workspace.with_design(&edits) {
            Ok(edited) => {
                self.install_edit(edited, "Álabe β(r)");
                self.blade_open = false;
                true
            }
            Err(errors) => {
                self.blade_errors = errors;
                false
            }
        }
    }

    pub(crate) fn reset_blade(&mut self) {
        let Some(project) = &self.project else {
            return;
        };
        self.blade_edits = design_edits(&project.project);
        self.blade_edits.beta_bow1.clear();
        self.blade_edits.beta_bow2.clear();
        self.blade_edits.beta_bow1_hub.clear();
        self.blade_edits.beta_bow2_hub.clear();
        self.blade_edits.beta_bow1_shroud.clear();
        self.blade_edits.beta_bow2_shroud.clear();
        self.blade_edits.beta_hold1.clear();
        self.blade_edits.beta_hold2.clear();
        self.blade_edits.thickness_hub.clear();
        self.blade_edits.thickness_shroud.clear();
        self.blade_edits.draft_angle.clear();
        self.blade_edits.outlet_hub_radius.clear();
        self.blade_edits.beta_abscissa.clear();
        self.preview_blade();
    }

    pub(crate) fn open_results(&mut self) {
        if self.project.is_none() {
            self.open_new_project();
            return;
        }
        self.dismiss_sheets();
        self.point_modal = false;
        self.form = None;
        self.form_for_new = false;
        self.results_open = true;
        self.start = false;
    }

    pub(crate) fn open_curves(&mut self) {
        if self.project.is_none() {
            self.open_new_project();
            return;
        }
        self.dismiss_sheets();
        self.point_modal = false;
        self.form = None;
        self.form_for_new = false;
        self.curves_open = true;
        self.start = false;
    }

    pub(crate) fn open_diagnostics(&mut self) {
        if self.project.is_none() {
            self.open_new_project();
            return;
        }
        self.dismiss_sheets();
        self.diagnostics_open = true;
        self.start = false;
    }

    pub(crate) fn open_report(&mut self) {
        if self.project.is_none() {
            self.open_new_project();
            return;
        }
        self.dismiss_sheets();
        self.report_open = true;
        self.start = false;
        self.refresh_report();
    }

    pub(crate) fn set_report_points(&mut self, points: usize) {
        self.report_points = points;
        self.refresh_report();
    }

    fn refresh_report(&mut self) {
        let Some(workspace) = &self.project else {
            self.report_json = None;
            return;
        };
        match workspace.report(self.report_points) {
            Ok(report) => match serde_json::to_string_pretty(&report) {
                Ok(json) => {
                    self.report_json = Some(json);
                    self.error = None;
                }
                Err(error) => {
                    self.report_json = None;
                    self.error = Some(UiError::message(
                        "No se pudo preparar el informe",
                        error.to_string(),
                    ));
                }
            },
            Err(errors) => {
                self.report_json = None;
                self.error = Some(UiError::with_diagnostics(
                    "No se pudo preparar el informe",
                    errors.join(" · "),
                    Vec::new(),
                ));
            }
        }
    }

    pub(crate) fn export_report(&mut self) {
        let Some(workspace) = &self.project else {
            self.say("No hay proyecto que informar.");
            return;
        };
        let report = match workspace.report(self.report_points) {
            Ok(report) => report,
            Err(errors) => {
                self.error = Some(UiError::with_diagnostics(
                    "No se pudo preparar el informe",
                    errors.join(" · "),
                    Vec::new(),
                ));
                return;
            }
        };
        let json = match serde_json::to_string_pretty(&report) {
            Ok(json) => json,
            Err(error) => {
                self.error = Some(UiError::message(
                    "No se pudo escribir el informe",
                    error.to_string(),
                ));
                return;
            }
        };
        let Some(path) = pick_export(
            &format!("{}-informe", workspace.name()),
            "json",
            "Informe JSON",
        ) else {
            return;
        };
        match std::fs::write(&path, json) {
            Ok(()) => {
                self.report_json = Some(
                    serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".to_string()),
                );
                self.say(format!("Informe exportado: {}", path.display()));
            }
            Err(error) => {
                self.error = Some(UiError::message(
                    "No se pudo exportar el informe",
                    format!("{}: {error}", path.display()),
                ));
            }
        }
    }

    pub(crate) fn open_geometry(&mut self, tab: GeometryTab) {
        let Some(workspace) = &self.project else {
            self.open_new_project();
            return;
        };
        let mut errors = Vec::new();
        self.meridian = match workspace.meridian() {
            Ok(model) => Some(model),
            Err(error) => {
                errors.extend(error);
                None
            }
        };
        self.plan = match workspace.plan() {
            Ok(model) => Some(model),
            Err(error) => {
                errors.extend(error);
                None
            }
        };
        if self.meridian.is_none() && self.plan.is_none() {
            self.error = Some(UiError::with_diagnostics(
                "No se pudo dibujar la geometría",
                errors.join(" · "),
                Vec::new(),
            ));
            return;
        }
        self.geometry_tab = tab;
        self.dismiss_sheets();
        self.geometry_open = true;
        self.start = false;
        if !errors.is_empty() {
            self.say(errors.join(" · "));
        }
    }

    pub(crate) fn select_geometry(&mut self, tab: GeometryTab) {
        self.geometry_tab = tab;
    }

    pub(crate) fn export_geometry(&mut self, tab: GeometryTab) {
        let Some(workspace) = &self.project else {
            return;
        };
        let (csv, fingerprint, suffix, extension, label) = match tab {
            GeometryTab::Meridian => {
                let Some(model) = &self.meridian else {
                    return;
                };
                (
                    model.to_csv(),
                    model.fingerprint_text(),
                    "meridiano",
                    "csv",
                    "Meridiano CSV",
                )
            }
            GeometryTab::Plan => {
                let Some(model) = &self.plan else {
                    return;
                };
                let model = crate::project::impeller_plan(model);
                (
                    model.to_csv(),
                    model.fingerprint_text(),
                    "planta",
                    "csv",
                    "Planta del impulsor CSV",
                )
            }
        };
        let Some(path) = pick_export(&format!("{}-{suffix}", workspace.name()), extension, label)
        else {
            return;
        };
        match std::fs::write(&path, csv) {
            Ok(()) => self.say(format!(
                "{} exportado: {} · huella {fingerprint}",
                if tab == GeometryTab::Plan {
                    "Planta"
                } else {
                    "Meridiano"
                },
                path.display()
            )),
            Err(error) => {
                self.error = Some(UiError::message(
                    "No se pudo exportar la geometría",
                    format!("{}: {error}", path.display()),
                ));
            }
        }
    }

    pub(crate) fn export_both_geometry(&mut self) {
        self.export_geometry(GeometryTab::Meridian);
        if self.error.is_none() {
            self.export_geometry(GeometryTab::Plan);
        }
    }

    pub(crate) fn open_summary(&mut self) {
        if self.project.is_none() {
            self.open_new_project();
            return;
        }
        self.dismiss_sheets();
        self.summary_open = true;
        self.start = false;
    }

    pub(crate) fn filtered_diagnostics(&self) -> Vec<&Diagnostic> {
        let Some(workspace) = &self.project else {
            return Vec::new();
        };
        workspace
            .diagnostics
            .iter()
            .filter(|diagnostic| match self.diagnostic_filter {
                DiagnosticFilter::All => true,
                DiagnosticFilter::Warnings => diagnostic.severity == hm_core::Severity::Warning,
                DiagnosticFilter::Errors => diagnostic.is_error(),
            })
            .collect()
    }

    pub(crate) fn apply_impeller_locks(&mut self, blades: &str, beta: &str) -> bool {
        let Some(workspace) = &self.project else {
            self.open_new_project();
            return false;
        };
        let edits = DesignEdits {
            blade_count: blades.trim().to_string(),
            beta2: beta.trim().to_string(),
            ..design_edits(&workspace.project)
        };
        match workspace.with_design(&edits) {
            Ok(edited) => {
                self.install_edit(edited, "Rodete");
                self.impeller_open = false;
                true
            }
            Err(errors) => {
                self.impeller_errors = errors;
                false
            }
        }
    }

    pub(crate) fn open_new_project(&mut self) {
        let point = self
            .project
            .as_ref()
            .and_then(|project| project.point().ok())
            .unwrap_or_default();
        self.form = Some(PointForm::from_point(&point));
        self.form_errors.clear();
        self.start = false;
        self.point_modal = false;
        self.form_for_new = true;
        self.browser_open = false;
        self.dismiss_sheets();
    }

    pub(crate) fn open_point_modal(&mut self) {
        let Some(project) = &self.project else {
            self.open_new_project();
            return;
        };
        let point = match project.point() {
            Ok(point) => point,
            Err(error) => {
                self.error = Some(UiError::message("Punto de diseño", error));
                return;
            }
        };
        self.form = Some(PointForm::from_point(&point));
        self.form_errors.clear();
        self.dismiss_sheets();
        self.point_modal = true;
        self.form_for_new = false;
        self.start = false;
    }

    pub(crate) fn close_form(&mut self) {
        self.form = None;
        self.form_errors.clear();
        self.point_modal = false;
        self.form_for_new = false;
        if self.project.is_none() {
            self.start = true;
        } else {
            self.browser_open = true;
        }
    }

    pub(crate) fn generate_from_form(&mut self) -> bool {
        let Some(form) = &self.form else {
            self.open_new_project();
            return false;
        };
        let point = match form.parse() {
            Ok(point) => point,
            Err(errors) => {
                self.form_errors = errors;
                return false;
            }
        };
        if self.form_for_new || self.project.is_none() {
            let name = name_for(&point);
            return match Workspace::generate(&point, &name) {
                Ok(workspace) => {
                    self.install_new(workspace, "Punto");
                    true
                }
                Err(errors) => {
                    self.form_errors = errors;
                    false
                }
            };
        }
        let Some(workspace) = &self.project else {
            return false;
        };
        match workspace.with_point(&point) {
            Ok(edited) => {
                self.install_edit(edited, "Punto");
                true
            }
            Err(errors) => {
                self.form_errors = errors;
                false
            }
        }
    }

    pub(crate) fn generate_sample(&mut self, point: DesignPoint) -> bool {
        let name = name_for(&point);
        match Workspace::generate(&point, &name) {
            Ok(workspace) => {
                self.install_new(workspace, "Punto");
                true
            }
            Err(errors) => {
                self.error = Some(UiError::with_diagnostics(
                    "El ejemplo no calcula",
                    errors.join(" · "),
                    Vec::new(),
                ));
                false
            }
        }
    }

    pub(crate) fn recalculate(&mut self, reselect: bool) -> bool {
        let Some(workspace) = &self.project else {
            self.open_new_project();
            return false;
        };
        match workspace.recalculated(reselect) {
            Ok(edited) => {
                let action = if reselect {
                    "Reseleccionar"
                } else {
                    "Recalcular"
                };
                self.install_edit(edited, action);
                self.say(if reselect {
                    "Selecciones rehechas y proyecto recalculado."
                } else {
                    "Parámetros automáticos puestos al día."
                });
                true
            }
            Err(errors) => {
                self.error = Some(UiError::with_diagnostics(
                    "No se pudo recalcular",
                    errors.join(" · "),
                    Vec::new(),
                ));
                false
            }
        }
    }

    pub(crate) fn request_open(&mut self) {
        if self.dirty() {
            self.pending = Some(Pending::Open);
        } else {
            self.open_dialog();
        }
    }

    pub(crate) fn request_open_path(&mut self, path: PathBuf) {
        if self.dirty() {
            self.pending = Some(Pending::OpenPath(path));
        } else {
            self.open_path(path);
        }
    }

    pub(crate) fn request_sample(&mut self, index: usize) -> bool {
        if self.dirty() {
            self.pending = Some(Pending::Sample(index));
            false
        } else {
            self.load_sample_at(index)
        }
    }

    pub(crate) fn load_sample_at(&mut self, index: usize) -> bool {
        let Some((_, _, point)) = design::SAMPLES.get(index) else {
            return false;
        };
        self.generate_sample(*point)
    }

    pub(crate) fn open_dialog(&mut self) {
        if let Some(path) = pick_open() {
            self.open_path(path);
        }
    }

    pub(crate) fn open_path(&mut self, path: PathBuf) -> bool {
        let project = match hm_project::Project::load(&path) {
            Ok(project) => project,
            Err(error) => {
                self.error = Some(UiError::message(
                    "No se pudo abrir el proyecto",
                    format!("{}: {error}", path.display()),
                ));
                return false;
            }
        };
        match Workspace::open(project) {
            Ok((workspace, _)) => {
                self.install_opened(workspace, path);
                true
            }
            Err(errors) => {
                self.error = Some(UiError::with_diagnostics(
                    "El proyecto no se puede editar",
                    errors.join(" · "),
                    Vec::new(),
                ));
                false
            }
        }
    }

    pub(crate) fn save(&mut self) -> bool {
        match self.path.clone() {
            Some(path) => self.save_to(path),
            None => self.save_as(),
        }
    }

    pub(crate) fn save_as(&mut self) -> bool {
        let Some(workspace) = &self.project else {
            self.say("No hay proyecto que guardar.");
            return false;
        };
        let Some(path) = pick_save(self.path.as_deref(), workspace.name()) else {
            return false;
        };
        self.save_to(path)
    }

    fn save_to(&mut self, path: PathBuf) -> bool {
        let Some(workspace) = &self.project else {
            self.say("No hay proyecto que guardar.");
            return false;
        };
        match workspace.save(&path) {
            Ok(()) => {
                crate::project::remember(&path);
                self.recents = crate::project::recents();
                self.path = Some(path);
                self.saved_revision = Some(self.revision());
                self.say("Proyecto guardado.");
                true
            }
            Err(error) => {
                self.error = Some(UiError::message(
                    "No se pudo guardar el proyecto",
                    format!("{}: {error}", path.display()),
                ));
                false
            }
        }
    }

    /// Guarda si hace falta y sigue con lo que estaba esperando.
    pub(crate) fn save_then_pending(&mut self, ctx: &eframe::egui::Context) -> bool {
        let saved = if self.path.is_some() {
            self.save()
        } else {
            self.save_as()
        };
        if saved {
            self.continue_pending(ctx);
        }
        saved
    }

    pub(crate) fn continue_pending(&mut self, ctx: &eframe::egui::Context) {
        match self.pending.take() {
            Some(Pending::Open) => self.open_dialog(),
            Some(Pending::OpenPath(path)) => {
                self.open_path(path);
            }
            Some(Pending::Sample(index)) => {
                self.load_sample_at(index);
            }
            Some(Pending::Quit) => {
                self.allow_close = true;
                ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Close);
            }
            None => {}
        }
    }

    pub(crate) fn cancel_pending(&mut self) {
        self.pending = None;
    }

    pub(crate) fn undo(&mut self) -> bool {
        if !self.journal.can_undo() {
            self.say("No hay nada que deshacer.");
            return false;
        }
        let Some(snapshot) = self.journal.undo() else {
            return false;
        };
        self.project = Some(Workspace::from_snapshot(snapshot));
        self.mesh_generation = self.mesh_generation.wrapping_add(1);
        self.last_action = "Deshacer".to_string();
        self.close_sheets();
        true
    }

    pub(crate) fn redo(&mut self) -> bool {
        if !self.journal.can_redo() {
            self.say("No hay nada que rehacer.");
            return false;
        }
        let Some(snapshot) = self.journal.redo() else {
            return false;
        };
        self.project = Some(Workspace::from_snapshot(snapshot));
        self.mesh_generation = self.mesh_generation.wrapping_add(1);
        self.last_action = "Rehacer".to_string();
        self.close_sheets();
        true
    }

    fn install_new(&mut self, workspace: Workspace, action: &str) {
        self.next_revision = 1;
        self.saved_revision = None;
        self.path = None;
        let snapshot = workspace.snapshot(0);
        self.journal.reset(snapshot);
        self.finish_install(workspace, action);
    }

    fn install_opened(&mut self, workspace: Workspace, path: PathBuf) {
        self.next_revision = 1;
        self.saved_revision = Some(0);
        self.path = Some(path.clone());
        let snapshot = workspace.snapshot(0);
        self.journal.reset(snapshot);
        crate::project::remember(&path);
        self.recents = crate::project::recents();
        self.finish_install(workspace, "Abrir");
    }

    fn install_edit(&mut self, workspace: Workspace, action: &str) {
        let revision = self.next_revision;
        self.next_revision += 1;
        let snapshot = workspace.snapshot(revision);
        self.journal.push(snapshot);
        self.finish_install(workspace, action);
    }

    fn finish_install(&mut self, workspace: Workspace, action: &str) {
        self.project = Some(workspace);
        self.mesh_generation = self.mesh_generation.wrapping_add(1);
        self.last_action = action.to_string();
        self.form = None;
        self.form_errors.clear();
        self.point_modal = false;
        self.form_for_new = false;
        self.start = false;
        self.browser_open = true;
        self.status = None;
        self.close_sheets();
    }

    fn close_sheets(&mut self) {
        self.impeller_open = false;
        self.sketch_open = false;
        self.blade_open = false;
        self.results_open = false;
        self.curves_open = false;
        self.diagnostics_open = false;
        self.report_open = false;
        self.geometry_open = false;
        self.summary_open = false;
        self.palette_open = false;
        self.impeller_errors.clear();
    }

    pub(crate) fn project_name(&self) -> &str {
        self.project.as_ref().map_or("Sin título", Workspace::name)
    }

    pub(crate) fn title(&self) -> String {
        if self.project.is_none() {
            return "HidroMac Flow".to_string();
        }
        let mark = if self.dirty() { " ●" } else { "" };
        format!("{}{} — HidroMac Flow", self.project_name(), mark)
    }

    pub(crate) fn status_line(&self) -> String {
        match &self.project {
            Some(project) => project.status_line(),
            None => "Sin proyecto · 0 fórmulas · SI".to_string(),
        }
    }

    pub(crate) fn metrics(&self) -> Vec<(String, String)> {
        self.project
            .as_ref()
            .map(|project| project.metrics().to_vec())
            .unwrap_or_default()
    }

    pub(crate) fn warnings(&self) -> Vec<String> {
        self.project
            .as_ref()
            .map(Workspace::warnings)
            .unwrap_or_default()
    }
}

fn name_for(point: &DesignPoint) -> String {
    design::SAMPLES
        .iter()
        .find(|(_, _, sample)| sample == point)
        .map(|(title, _, _)| (*title).to_string())
        .unwrap_or_else(|| format!("Bomba {:.0}/{:.0}", point.q_m3h, point.h_m))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generating_a_sample_fills_the_project_and_the_journal() {
        let mut state = State::default();
        assert!(state.generate_sample(DesignPoint::default()));
        assert!(state.project.is_some());
        assert!(!state.start);
        assert!(state.browser_open);
        assert_eq!(state.journal.len(), 1);
        assert!(!state.project_name().is_empty());
        assert!(state.dirty());
    }

    #[test]
    fn undo_and_redo_walk_the_journal() {
        let mut state = State::default();
        assert!(state.generate_sample(DesignPoint::default()));
        state.open_point_modal();
        state.form.as_mut().unwrap().h = "50".to_string();
        assert!(state.generate_from_form());
        assert_eq!(state.project.as_ref().unwrap().point().unwrap().h_m, 50.0);
        assert!(state.undo());
        assert_eq!(state.project.as_ref().unwrap().point().unwrap().h_m, 45.0);
        assert!(state.redo());
        assert_eq!(state.project.as_ref().unwrap().point().unwrap().h_m, 50.0);
    }

    #[test]
    fn the_new_project_form_generates_and_reports_errors() {
        let mut state = State::default();
        state.open_new_project();
        assert!(state.generate_from_form());
        assert!(state.project.is_some());
        assert!(state.form.is_none());

        state.open_new_project();
        state.form.as_mut().unwrap().q = "no es un número".to_string();
        assert!(!state.generate_from_form());
        assert!(!state.form_errors.is_empty());
        assert!(state.form.is_some());
    }

    #[test]
    fn opening_a_new_project_hides_the_old_mesh_until_it_is_regenerated() {
        let mut state = State::default();
        assert!(state.generate_sample(DesignPoint::default()));
        state.open_new_project();
        assert!(state.form_for_new);
        assert!(state.form.is_some());
        assert!(!state.browser_open);
    }

    #[test]
    fn opening_the_impeller_without_a_project_asks_for_the_point() {
        let mut state = State::default();
        state.open_impeller();
        assert!(state.form_for_new);
        assert!(!state.impeller_open);
    }

    #[test]
    fn opening_the_impeller_copies_a_locked_blade_count() {
        let mut state = State::default();
        assert!(state.generate_sample(DesignPoint {
            blade_count: Some(6),
            ..DesignPoint::default()
        }));
        state.open_impeller();
        assert!(state.impeller_open);
        assert_eq!(state.impeller_blades, "6");
        assert!(state.impeller_beta.is_empty());
    }

    #[test]
    fn editing_the_point_keeps_a_locked_blade_count() {
        let mut state = State::default();
        assert!(state.generate_sample(DesignPoint {
            blade_count: Some(6),
            ..DesignPoint::default()
        }));
        state.open_point_modal();
        assert!(state.generate_from_form());
        assert_eq!(
            state
                .project
                .as_ref()
                .unwrap()
                .analysis
                .result
                .selection
                .blade_count,
            6
        );
    }

    #[test]
    fn the_meridian_editor_previews_and_applies() {
        let mut state = State::default();
        assert!(state.generate_sample(DesignPoint::default()));
        state.open_meridian_sketch();
        assert!(state.sketch_open);
        assert!(state.meridian_preview.is_some());
        state.meridian_form.hub_diameter = "40".to_string();
        state.preview_meridian();
        assert!(state.meridian_errors.is_empty());
        assert!(state.apply_meridian());
        assert!(!state.sketch_open);
        let edits = hm_engine::meridian_edits(&state.project.as_ref().unwrap().project);
        assert_eq!(edits.hub_diameter, Some(40.0));
        assert!(state.undo());
    }

    #[test]
    fn the_blade_editor_previews_and_applies() {
        let mut state = State::default();
        assert!(state.generate_sample(DesignPoint::default()));
        state.open_blade_editor();
        assert!(state.blade_open);
        assert!(state.blade_preview.is_some());
        state.blade_edits.beta_bow1 = "8".to_string();
        state.preview_blade();
        assert!(state.blade_errors.is_empty());
        assert!(state.apply_blade());
        assert!(!state.blade_open);
        let result = &state.project.as_ref().unwrap().analysis.result;
        assert!((result.selection.blade_bow_deg.0 - 8.0).abs() < 1.0e-9);
        assert!(state.undo());
    }

    #[test]
    fn the_diagnostic_filters_split_warnings_and_errors() {
        let mut state = State::default();
        assert!(state.generate_sample(DesignPoint::default()));
        state.diagnostic_filter = DiagnosticFilter::All;
        let all = state.filtered_diagnostics().len();
        state.diagnostic_filter = DiagnosticFilter::Warnings;
        let warnings = state.filtered_diagnostics().len();
        state.diagnostic_filter = DiagnosticFilter::Errors;
        let errors = state.filtered_diagnostics().len();
        assert!(warnings + errors <= all);
        assert!(all > 0);
    }

    #[test]
    fn opening_the_report_stores_json_and_respects_the_points() {
        let mut state = State::default();
        assert!(state.generate_sample(DesignPoint::default()));
        state.open_report();
        let json = state.report_json.as_ref().expect("informe preparado");
        assert!(json.contains(hm_engine::REPORT_FORMAT));
        state.set_report_points(11);
        let json = state.report_json.as_ref().expect("informe preparado");
        let value: serde_json::Value = serde_json::from_str(json).expect("json válido");
        assert_eq!(value["curve"].as_array().expect("curva").len(), 11);
    }

    #[test]
    fn saving_and_opening_restores_the_project() {
        let mut state = State::default();
        assert!(state.generate_sample(DesignPoint::default()));
        let path = std::env::temp_dir().join(format!(
            "hmflow-state-{}-{}.hmf",
            std::process::id(),
            state.journal.len()
        ));
        assert!(state.save_to(path.clone()));
        assert!(!state.dirty());
        let mut opened = State::default();
        assert!(opened.open_path(path.clone()));
        assert_eq!(opened.project_name(), state.project_name());
        assert!(!opened.dirty());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn an_edit_marks_the_project_dirty_and_undo_cleans_it() {
        let mut state = State::default();
        assert!(state.generate_sample(DesignPoint::default()));
        let path = std::env::temp_dir().join(format!(
            "hmflow-dirty-{}-{}.hmf",
            std::process::id(),
            state.journal.len()
        ));
        assert!(state.save_to(path.clone()));
        assert!(!state.dirty());
        state.open_point_modal();
        state.form.as_mut().unwrap().h = "50".to_string();
        assert!(state.generate_from_form());
        assert!(state.dirty());
        assert!(state.undo());
        assert!(!state.dirty());
        let _ = std::fs::remove_file(path);
    }
}
