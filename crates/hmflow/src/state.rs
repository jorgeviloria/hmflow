//! Estado de la ventana: proyecto, formulario, modal y journal.

use std::path::PathBuf;

use hm_core::Diagnostic;
use hm_engine::{DesignEdits, design_edits};

use crate::catalogue::{Tab, Workspace as WorkspaceTab};
use crate::design::{self, DesignPoint, PointForm};
use crate::project::{Journal, Workspace, pick_open, pick_save};

/// Lo que espera a que el usuario decida si guarda.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Pending {
    Open,
    OpenPath(PathBuf),
    Sample(usize),
    Quit,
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
    pub results_open: bool,
    pub curves_open: bool,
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
            results_open: false,
            curves_open: false,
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
        self.results_open = false;
        self.curves_open = false;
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
        self.results_open = false;
        self.curves_open = false;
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
