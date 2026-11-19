//! Estado de la ventana: proyecto, formulario, modal y journal.

use crate::catalogue::{Tab, Workspace};
use crate::design::{self, DesignOutcome, DesignPoint, Journal, PointForm};

pub(crate) struct State {
    pub workspace: Workspace,
    pub tab: Tab,
    pub browser_open: bool,
    pub start: bool,
    pub command: String,
    pub status: Option<String>,

    pub project: Option<DesignOutcome>,
    pub form: Option<PointForm>,
    pub form_errors: Vec<String>,
    pub point_modal: bool,
    pub form_for_new: bool,
    pub journal: Journal,
    pub mesh_generation: u64,
}

impl Default for State {
    fn default() -> Self {
        Self {
            workspace: Workspace::Diseno,
            tab: Tab::Punto,
            browser_open: true,
            start: true,
            command: String::new(),
            status: None,
            project: None,
            form: None,
            form_errors: Vec::new(),
            point_modal: false,
            form_for_new: false,
            journal: Journal::default(),
            mesh_generation: 0,
        }
    }
}

impl State {
    pub(crate) fn select_workspace(&mut self, workspace: Workspace) {
        self.workspace = workspace;
        self.tab = workspace.first_tab();
    }

    pub(crate) fn select_tab(&mut self, tab: Tab) {
        self.tab = tab;
    }

    pub(crate) fn say(&mut self, text: impl Into<String>) {
        self.status = Some(text.into());
    }

    pub(crate) fn open_start(&mut self) {
        self.start = true;
        self.form = None;
        self.form_errors.clear();
        self.point_modal = false;
        self.form_for_new = false;
    }

    pub(crate) fn open_new_project(&mut self) {
        let point = self
            .project
            .as_ref()
            .map_or_else(DesignPoint::default, |project| project.point);
        self.form = Some(PointForm::from_point(&point));
        self.form_errors.clear();
        self.start = false;
        self.point_modal = false;
        self.form_for_new = true;
        self.browser_open = false;
    }

    pub(crate) fn open_point_modal(&mut self) {
        let Some(project) = &self.project else {
            self.open_new_project();
            return;
        };
        self.form = Some(PointForm::from_point(&project.point));
        self.form_errors.clear();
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
        self.apply(point, true)
    }

    pub(crate) fn generate_sample(&mut self, point: DesignPoint) -> bool {
        self.apply(point, true)
    }

    pub(crate) fn undo(&mut self) -> bool {
        if !self.journal.can_undo() {
            self.say("No hay nada que deshacer.");
            return false;
        }
        let Some(point) = self.journal.undo() else {
            return false;
        };
        self.apply(point, false)
    }

    pub(crate) fn redo(&mut self) -> bool {
        if !self.journal.can_redo() {
            self.say("No hay nada que rehacer.");
            return false;
        }
        let Some(point) = self.journal.redo() else {
            return false;
        };
        self.apply(point, false)
    }

    fn apply(&mut self, point: DesignPoint, record: bool) -> bool {
        match design::generate(&point) {
            Ok(project) => {
                self.project = Some(project);
                self.mesh_generation = self.mesh_generation.wrapping_add(1);
                if record {
                    self.journal.push(point);
                }
                self.form = None;
                self.form_errors.clear();
                self.point_modal = false;
                self.form_for_new = false;
                self.start = false;
                self.browser_open = true;
                self.status = None;
                true
            }
            Err(errors) => {
                self.form = Some(PointForm::from_point(&point));
                self.form_errors = errors;
                self.browser_open = false;
                false
            }
        }
    }

    pub(crate) fn project_name(&self) -> &str {
        self.project
            .as_ref()
            .map_or("Untitled", |project| project.name.as_str())
    }

    pub(crate) fn status_line(&self) -> String {
        match &self.project {
            Some(project) => {
                let metrics = project.metrics();
                metrics
                    .iter()
                    .map(|(label, value)| format!("{label} {value}"))
                    .collect::<Vec<_>>()
                    .join(" · ")
                    + " · SI"
            }
            None => "Sin proyecto · 0 fórmulas · SI".to_string(),
        }
    }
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
    }

    #[test]
    fn undo_and_redo_walk_the_journal() {
        let mut state = State::default();
        assert!(state.generate_sample(DesignPoint::default()));
        let higher = DesignPoint {
            h_m: 50.0,
            ..DesignPoint::default()
        };
        assert!(state.generate_sample(higher));
        assert_eq!(state.project.as_ref().unwrap().point.h_m, 50.0);
        assert!(state.undo());
        assert_eq!(state.project.as_ref().unwrap().point.h_m, 45.0);
        assert!(state.redo());
        assert_eq!(state.project.as_ref().unwrap().point.h_m, 50.0);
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
}
