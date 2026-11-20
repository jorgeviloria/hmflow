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
    pub impeller_open: bool,
    pub impeller_blades: String,
    pub impeller_beta: String,
    pub impeller_errors: Vec<String>,
    pub results_open: bool,
    pub palette_open: bool,
    pub palette_query: String,
    pub palette_selected: usize,
    pub palette_focus: bool,
    pub show_impeller: bool,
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
            impeller_open: false,
            impeller_blades: String::new(),
            impeller_beta: String::new(),
            impeller_errors: Vec::new(),
            results_open: false,
            palette_open: false,
            palette_query: String::new(),
            palette_selected: 0,
            palette_focus: false,
            show_impeller: true,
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
        self.dismiss_sheets();
    }

    fn dismiss_sheets(&mut self) {
        self.impeller_open = false;
        self.results_open = false;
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
        let point = project.point;
        self.dismiss_sheets();
        self.point_modal = false;
        self.form = None;
        self.form_for_new = false;
        self.impeller_blades = point
            .blade_count
            .map(|count| count.to_string())
            .unwrap_or_default();
        self.impeller_beta = point
            .beta2_deg
            .map(|degrees| {
                if (degrees - degrees.round()).abs() < 1.0e-6 {
                    format!("{degrees:.0}")
                } else {
                    format!("{degrees:.1}")
                }
            })
            .unwrap_or_default();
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

    pub(crate) fn apply_impeller_locks(&mut self, blades: &str, beta: &str) -> bool {
        let Some(current) = self.project.as_ref().map(|project| project.point) else {
            self.open_new_project();
            return false;
        };
        let mut errors = Vec::new();
        let blade_count = if blades.trim().is_empty() {
            None
        } else {
            match blades.trim().parse::<u32>() {
                Ok(count) if (3..=12).contains(&count) => Some(count),
                Ok(_) => {
                    errors.push("El número de álabes tiene que estar entre 3 y 12.".to_string());
                    None
                }
                Err(_) => {
                    errors.push("El número de álabes no es un entero.".to_string());
                    None
                }
            }
        };
        let beta2_deg = if beta.trim().is_empty() {
            None
        } else {
            match beta.trim().replace(',', ".").parse::<f64>() {
                Ok(degrees) if (15.0..=45.0).contains(&degrees) => Some(degrees),
                Ok(_) => {
                    errors.push("β2 tiene que estar entre 15 y 45 grados.".to_string());
                    None
                }
                Err(_) => {
                    errors.push("β2 no es un número válido.".to_string());
                    None
                }
            }
        };
        if !errors.is_empty() {
            self.impeller_errors = errors;
            return false;
        }
        self.apply(
            DesignPoint {
                blade_count,
                beta2_deg,
                ..current
            },
            true,
        )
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
        self.dismiss_sheets();
    }

    pub(crate) fn open_point_modal(&mut self) {
        let Some(project) = &self.project else {
            self.open_new_project();
            return;
        };
        let point = project.point;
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
        let mut point = match form.parse() {
            Ok(point) => point,
            Err(errors) => {
                self.form_errors = errors;
                return false;
            }
        };
        if self.point_modal
            && let Some(project) = &self.project
        {
            point.blade_count = project.point.blade_count;
            point.beta2_deg = project.point.beta2_deg;
        }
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
                self.impeller_open = false;
                self.results_open = false;
                self.palette_open = false;
                self.impeller_errors.clear();
                self.status = None;
                true
            }
            Err(errors) => {
                if self.impeller_open {
                    self.impeller_errors = errors;
                    return false;
                }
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
            .map_or("Sin título", |project| project.name.as_str())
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
        assert_eq!(state.project.as_ref().unwrap().point.blade_count, Some(6));
        assert_eq!(
            state.project.as_ref().unwrap().result.selection.blade_count,
            6
        );
    }
}
