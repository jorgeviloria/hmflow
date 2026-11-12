//! Los ocho pasos del proceso de diseño y las pestañas de cada uno.
//!
//! Todo aquí es lógica pura, sin pintar: qué pasos hay, qué pestañas tiene
//! cada uno y cómo se leen `HMF_STEP`, `HMF_VIEW` y el viejo `HMF_TAB`.

/// Un paso del proceso, en el orden de la ventana.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Step {
    Point,
    Main,
    Meridian,
    BladeAngles,
    BladeEdges,
    Volute,
    Performance,
    Report,
}

impl Step {
    pub(crate) const ALL: [Step; 8] = [
        Step::Point,
        Step::Main,
        Step::Meridian,
        Step::BladeAngles,
        Step::BladeEdges,
        Step::Volute,
        Step::Performance,
        Step::Report,
    ];

    /// 1..=8, como se numera en el carril.
    pub(crate) fn number(self) -> usize {
        match self {
            Step::Point => 1,
            Step::Main => 2,
            Step::Meridian => 3,
            Step::BladeAngles => 4,
            Step::BladeEdges => 5,
            Step::Volute => 6,
            Step::Performance => 7,
            Step::Report => 8,
        }
    }

    pub(crate) fn title(self) -> &'static str {
        match self {
            Step::Point => "Punto de diseño",
            Step::Main => "Dimensiones principales",
            Step::Meridian => "Meridiano",
            Step::BladeAngles => "Álabe: ángulos",
            Step::BladeEdges => "Álabe: espesor y bordes",
            Step::Volute => "Voluta",
            Step::Performance => "Prestaciones",
            Step::Report => "Reporte",
        }
    }

    /// Las pestañas que ya tienen contenido; la primera es la de trabajo.
    pub(crate) fn panes(self) -> &'static [Pane] {
        match self {
            Step::Point => &[Pane::Data],
            Step::Main => &[Pane::Values, Pane::Model3d],
            Step::Meridian => &[Pane::Meridian, Pane::Model3d],
            Step::BladeAngles => &[Pane::Beta, Pane::Planform, Pane::Model3d],
            Step::BladeEdges => &[Pane::Thickness, Pane::Model3d],
            Step::Volute => &[Pane::Planform],
            Step::Performance => &[Pane::Curves],
            Step::Report => &[Pane::Preview],
        }
    }

    /// El botón «3D al lado» (pasos 3 a 5).
    pub(crate) fn side_3d(self) -> bool {
        matches!(self, Step::Meridian | Step::BladeAngles | Step::BladeEdges)
    }

    fn from_number(number: usize) -> Option<Step> {
        Step::ALL.into_iter().find(|step| step.number() == number)
    }
}

/// Una pestaña, es decir, una vista grande.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Pane {
    Data,
    Values,
    Meridian,
    Beta,
    Planform,
    Thickness,
    Model3d,
    Curves,
    Preview,
}

impl Pane {
    const ALL: [Pane; 9] = [
        Pane::Data,
        Pane::Values,
        Pane::Meridian,
        Pane::Beta,
        Pane::Planform,
        Pane::Thickness,
        Pane::Model3d,
        Pane::Curves,
        Pane::Preview,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Pane::Data => "Datos",
            Pane::Values => "Valores",
            Pane::Meridian => "Meridiano",
            Pane::Beta => "β(r)",
            Pane::Planform => "Planta",
            Pane::Thickness => "Espesor y bordes",
            Pane::Model3d => "3D",
            Pane::Curves => "Curvas",
            Pane::Preview => "Vista previa",
        }
    }

    /// El nombre que se escribe en `HMF_VIEW`.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Pane::Data => "data",
            Pane::Values => "values",
            Pane::Meridian => "meridian",
            Pane::Beta => "beta",
            Pane::Planform => "planform",
            Pane::Thickness => "thickness",
            Pane::Model3d => "model3d",
            Pane::Curves => "curves",
            Pane::Preview => "preview",
        }
    }

    fn from_key(key: &str) -> Option<Pane> {
        Pane::ALL.into_iter().find(|pane| pane.key() == key)
    }
}

/// La primera pestaña de un paso: la de trabajo.
fn first_pane(step: Step) -> Pane {
    step.panes()[0]
}

/// La pestaña de `HMF_VIEW` si pertenece al paso; si no, la primera. Un valor
/// que no es de ninguna pestaña avisa por `stderr`.
pub(crate) fn view_from_env(step: Step, value: Option<&str>) -> Pane {
    let Some(text) = value else {
        return first_pane(step);
    };
    match Pane::from_key(text) {
        Some(pane) if step.panes().contains(&pane) => pane,
        Some(_) => first_pane(step),
        None => {
            eprintln!("HMF_VIEW: no conozco {text:?}; uso la primera pestaña del paso");
            first_pane(step)
        }
    }
}

/// Paso y pestaña con que arranca la ventana. `HMF_STEP` (1..=8) manda; si no,
/// los nombres de las pestañas antiguas de `HMF_TAB`; sin nada, el paso 2.
pub(crate) fn start_from_env(
    step: Option<&str>,
    step_alias_tab: Option<&str>,
    view: Option<&str>,
) -> (Step, Pane) {
    if let Some(text) = step {
        match text.trim().parse().ok().and_then(Step::from_number) {
            Some(step) => return (step, view_from_env(step, view)),
            None => eprintln!("HMF_STEP: se espera un número de 1 a 8; llegó {text:?}"),
        }
    }
    let (step, pane) = match step_alias_tab {
        Some("curves") => (Step::Performance, Pane::Curves),
        Some("geometry") => (Step::BladeAngles, Pane::Beta),
        Some("meridian") => (Step::Meridian, Pane::Meridian),
        Some("model3d") => (Step::Main, Pane::Model3d),
        _ => (Step::Main, Pane::Values),
    };
    // `HMF_VIEW` también afina el paso que dieron los alias.
    match view {
        Some(_) => (step, view_from_env(step, view)),
        None => (step, pane),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eight_steps_in_the_order_of_the_spec() {
        assert_eq!(Step::ALL.len(), 8);
        assert_eq!(Step::ALL.map(|s| s.number()), [1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(Step::Meridian.title(), "Meridiano");
        assert_eq!(Step::BladeEdges.title(), "Álabe: espesor y bordes");
    }

    #[test]
    fn panes_per_step_match_the_table() {
        assert_eq!(Step::Point.panes(), [Pane::Data]);
        assert_eq!(Step::Main.panes(), [Pane::Values, Pane::Model3d]);
        assert_eq!(
            Step::BladeAngles.panes(),
            [Pane::Beta, Pane::Planform, Pane::Model3d]
        );
        assert_eq!(Step::Performance.panes(), [Pane::Curves]);
        assert_eq!(Step::Report.panes(), [Pane::Preview]);
    }

    #[test]
    fn every_step_has_a_first_pane_and_keys_are_unique() {
        for step in Step::ALL {
            assert!(!step.panes().is_empty(), "{step:?} sin pestañas");
        }
        let mut keys: Vec<_> = Pane::ALL.iter().map(|pane| pane.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), Pane::ALL.len());
        for pane in Pane::ALL {
            assert_eq!(Pane::from_key(pane.key()), Some(pane));
        }
    }

    #[test]
    fn side_3d_only_in_steps_3_to_5() {
        let with: Vec<_> = Step::ALL.into_iter().filter(|s| s.side_3d()).collect();
        assert_eq!(with, [Step::Meridian, Step::BladeAngles, Step::BladeEdges]);
    }

    #[test]
    fn view_outside_the_step_falls_back_to_its_first_pane() {
        assert_eq!(
            view_from_env(Step::Meridian, Some("curves")),
            Pane::Meridian
        );
        assert_eq!(
            view_from_env(Step::Meridian, Some("model3d")),
            Pane::Model3d
        );
        assert_eq!(view_from_env(Step::Meridian, None), Pane::Meridian);
        assert_eq!(view_from_env(Step::Meridian, Some("zzz")), Pane::Meridian);
    }

    #[test]
    fn old_tab_names_keep_working() {
        assert_eq!(
            start_from_env(None, Some("summary"), None),
            (Step::Main, Pane::Values)
        );
        assert_eq!(
            start_from_env(None, Some("curves"), None),
            (Step::Performance, Pane::Curves)
        );
        assert_eq!(
            start_from_env(None, Some("geometry"), None),
            (Step::BladeAngles, Pane::Beta)
        );
        assert_eq!(
            start_from_env(None, Some("meridian"), None),
            (Step::Meridian, Pane::Meridian)
        );
        assert_eq!(
            start_from_env(None, Some("model3d"), None),
            (Step::Main, Pane::Model3d)
        );
    }

    #[test]
    fn step_env_wins_and_bad_numbers_are_ignored() {
        assert_eq!(
            start_from_env(Some("5"), Some("curves"), Some("model3d")),
            (Step::BladeEdges, Pane::Model3d)
        );
        assert_eq!(
            start_from_env(Some("9"), None, None),
            (Step::Main, Pane::Values)
        );
        assert_eq!(
            start_from_env(Some("x"), None, None),
            (Step::Main, Pane::Values)
        );
    }
}
