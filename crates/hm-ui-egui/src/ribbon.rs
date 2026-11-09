//! Cinta superior: acciones con iconos, resultados clave y estado.
// Se quita al pintar la cinta (tarea 4 de B1).
#![allow(dead_code)]
//!
//! Esta primera parte es lógica pura (las fichas de resultados); el pintado
//! llega con la cinta misma.

use eframe::egui;

use crate::blade_beta::{BetaHistory, BetaSnapshot};
use crate::icons;
use crate::meridian;
use crate::model::{Inputs, Outcome};
use crate::steps::Step;

/// Una ficha de la cinta: etiqueta, valor y, si se puede abrir en el
/// inspector, la clave de su fila en el resumen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Figure {
    pub label: &'static str,
    pub value: String,
    pub key: Option<&'static str>,
}

/// d2, nq, η, NPSHr y P eje, en ese orden. Sin resultado, rayas y sin clave.
pub(crate) fn key_figures(outcome: Option<&Outcome>) -> [Figure; 5] {
    let dash = || "—".to_string();
    let figure = |label, key, value: Option<String>| Figure {
        label,
        key: value.as_ref().and(Some(key)),
        value: value.unwrap_or_else(dash),
    };
    let result = outcome.map(|outcome| &outcome.result);
    [
        figure(
            "d2",
            "d2",
            result.map(|r| format!("{:.0} mm", r.d2.si * 1000.0)),
        ),
        figure("nq", "nq", result.map(|r| format!("{:.0}", r.nq))),
        figure(
            "η",
            "eta",
            result.map(|r| format!("{:.1} %", r.eta * 100.0)),
        ),
        figure(
            "NPSHr",
            "npshr_d",
            result.map(|r| format!("{:.1} m", r.npshr_design.si)),
        ),
        figure(
            "P eje",
            "p_shaft",
            result.map(|r| format!("{:.1} kW", r.p_shaft.si / 1000.0)),
        ),
    ]
}

/// Sistema → Claro → Oscuro → Sistema.
pub(crate) fn next_theme(current: egui::ThemePreference) -> egui::ThemePreference {
    match current {
        egui::ThemePreference::System => egui::ThemePreference::Light,
        egui::ThemePreference::Light => egui::ThemePreference::Dark,
        egui::ThemePreference::Dark => egui::ThemePreference::System,
    }
}

/// El icono de la preferencia de tema actual.
pub(crate) fn theme_icon(preference: egui::ThemePreference) -> &'static str {
    match preference {
        egui::ThemePreference::System => icons::THEME_SYSTEM,
        egui::ThemePreference::Light => icons::THEME_LIGHT,
        egui::ThemePreference::Dark => icons::THEME_DARK,
    }
}

/// Los historiales que tiene la aplicación, uno por paso editable.
pub(crate) struct Histories<'a> {
    pub meridian: &'a mut meridian::History,
    pub beta: &'a mut BetaHistory,
}

/// Se puede deshacer en este paso. Solo Meridiano y Álabe β(r) tienen historial.
pub(crate) fn can_undo_step(step: Step, histories: &Histories) -> bool {
    match step {
        Step::Meridian => histories.meridian.can_undo(),
        Step::Blade => histories.beta.can_undo(),
        _ => false,
    }
}

/// Se puede rehacer en este paso.
pub(crate) fn can_redo_step(step: Step, histories: &Histories) -> bool {
    match step {
        Step::Meridian => histories.meridian.can_redo(),
        Step::Blade => histories.beta.can_redo(),
        _ => false,
    }
}

/// Deshace en el paso activo. `true` si cambió algo (hay que recalcular).
pub(crate) fn undo_step(step: Step, inputs: &mut Inputs, histories: &mut Histories) -> bool {
    match step {
        Step::Meridian => histories.meridian.undo(&mut inputs.meridian),
        Step::Blade => {
            let current = BetaSnapshot::of(inputs);
            histories
                .beta
                .undo(&current)
                .map(|s| s.apply(inputs))
                .is_some()
        }
        _ => false,
    }
}

/// Rehace en el paso activo. `true` si cambió algo.
pub(crate) fn redo_step(step: Step, inputs: &mut Inputs, histories: &mut Histories) -> bool {
    match step {
        Step::Meridian => histories.meridian.redo(&mut inputs.meridian),
        Step::Blade => {
            let current = BetaSnapshot::of(inputs);
            histories
                .beta
                .redo(&current)
                .map(|s| s.apply(inputs))
                .is_some()
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Basis, compute};

    #[test]
    fn figures_without_result_are_dashes() {
        let figures = key_figures(None);
        assert!(figures.iter().all(|f| f.value == "—" && f.key.is_none()));
    }

    #[test]
    fn figures_match_the_result() {
        let outcome = compute(&Inputs::default(), &Basis::default()).unwrap();
        let figures = key_figures(Some(&outcome));
        let labels: Vec<_> = figures.iter().map(|f| f.label).collect();
        assert_eq!(labels, ["d2", "nq", "η", "NPSHr", "P eje"]);
        assert!(figures[0].value.ends_with(" mm"));
        assert!(figures[2].value.ends_with(" %"));
        assert!(figures[3].value.ends_with(" m"));
        assert!(figures[4].value.ends_with(" kW"));
    }

    #[test]
    fn figure_keys_exist_in_the_summary() {
        let outcome = compute(&Inputs::default(), &Basis::default()).unwrap();
        let rows = crate::summary::rows(&outcome);
        for figure in key_figures(Some(&outcome)) {
            let key = figure.key.expect("con resultado todas tienen clave");
            assert!(
                rows.iter()
                    .any(|(_, group)| group.iter().any(|row| row.key == key)),
                "{key} no es una fila del resumen"
            );
        }
    }

    #[test]
    fn theme_cycles_through_the_three_preferences() {
        use egui::ThemePreference::{Dark, Light, System};
        assert_eq!(next_theme(System), Light);
        assert_eq!(next_theme(Light), Dark);
        assert_eq!(next_theme(Dark), System);
    }

    #[test]
    fn theme_icons_are_distinct_per_preference() {
        use egui::ThemePreference::{Dark, Light, System};
        let icons = [theme_icon(System), theme_icon(Light), theme_icon(Dark)];
        assert!(icons[0] != icons[1] && icons[1] != icons[2] && icons[0] != icons[2]);
    }

    #[test]
    fn undo_and_redo_follow_a_meridian_edit() {
        let mut inputs = Inputs::default();
        let mut meridian_history = meridian::History::default();
        let mut beta_history = BetaHistory::default();
        meridian_history.follow(&inputs.meridian);
        inputs.meridian.hub_diameter = "20 mm".into();
        meridian_history.record(&inputs.meridian, 1.0);
        let mut histories = Histories {
            meridian: &mut meridian_history,
            beta: &mut beta_history,
        };
        assert!(can_undo_step(Step::Meridian, &histories));
        assert!(!can_redo_step(Step::Meridian, &histories));
        assert!(undo_step(Step::Meridian, &mut inputs, &mut histories));
        assert_eq!(inputs.meridian.hub_diameter, "");
        assert!(can_redo_step(Step::Meridian, &histories));
        assert!(redo_step(Step::Meridian, &mut inputs, &mut histories));
        assert_eq!(inputs.meridian.hub_diameter, "20 mm");
    }

    #[test]
    fn undo_and_redo_follow_a_beta_edit() {
        let mut inputs = Inputs::default();
        let mut meridian_history = meridian::History::default();
        let mut beta_history = BetaHistory::default();
        beta_history.follow(&BetaSnapshot::of(&inputs));
        inputs.beta_bow1 = "6 deg".into();
        beta_history.record(&BetaSnapshot::of(&inputs), 1.0);
        let mut histories = Histories {
            meridian: &mut meridian_history,
            beta: &mut beta_history,
        };
        assert!(undo_step(Step::Blade, &mut inputs, &mut histories));
        assert_eq!(inputs.beta_bow1, "");
        assert!(redo_step(Step::Blade, &mut inputs, &mut histories));
        assert_eq!(inputs.beta_bow1, "6 deg");
    }

    #[test]
    fn other_steps_have_no_history() {
        let mut inputs = Inputs::default();
        let mut meridian_history = meridian::History::default();
        let mut beta_history = BetaHistory::default();
        let mut histories = Histories {
            meridian: &mut meridian_history,
            beta: &mut beta_history,
        };
        for step in [Step::Point, Step::Main, Step::Plan, Step::Performance] {
            assert!(!can_undo_step(step, &histories));
            assert!(!can_redo_step(step, &histories));
            assert!(!undo_step(step, &mut inputs, &mut histories));
            assert!(!redo_step(step, &mut inputs, &mut histories));
        }
    }
}
