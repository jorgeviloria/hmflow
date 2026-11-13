//! Los ocho pasos del proceso de diseño y las pestañas de cada uno.
//!
//! Todo aquí es lógica pura, sin pintar: qué pasos hay, qué pestañas tiene
//! cada uno y cómo se leen `HMF_STEP`, `HMF_VIEW` y el viejo `HMF_TAB`, más el
//! estado calculado de cada paso y sus valores clave.

use hm_core::{Diagnostic, Severity};

use crate::model::{FieldErrors, Inputs, Outcome};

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
            Step::Meridian => &[Pane::Meridian, Pane::Model3d, Pane::Readings],
            Step::BladeAngles => &[Pane::Beta, Pane::Planform, Pane::Model3d, Pane::Readings],
            Step::BladeEdges => &[
                Pane::Thickness,
                Pane::Profile,
                Pane::Model3d,
                Pane::Readings,
            ],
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
    Profile,
    Model3d,
    Readings,
    Curves,
    Preview,
}

impl Pane {
    const ALL: [Pane; 11] = [
        Pane::Data,
        Pane::Values,
        Pane::Meridian,
        Pane::Beta,
        Pane::Planform,
        Pane::Thickness,
        Pane::Profile,
        Pane::Model3d,
        Pane::Readings,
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
            Pane::Profile => "Perfil",
            Pane::Model3d => "3D",
            Pane::Readings => "Lecturas",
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
            Pane::Profile => "profile",
            Pane::Model3d => "model3d",
            Pane::Readings => "readings",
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

/// Solo para las capturas: `HMF_CHART=beta|thickness|profile` lleva a la
/// pestaña de esa gráfica si es del paso. `HMF_VIEW` manda: con él no se toca.
pub(crate) fn with_chart(
    start: (Step, Pane),
    view: Option<&str>,
    chart: Option<&str>,
) -> (Step, Pane) {
    let wanted = match chart {
        Some("beta") => Pane::Beta,
        Some("thickness") => Pane::Thickness,
        Some("profile") => Pane::Profile,
        _ => return start,
    };
    if view.is_some() || !start.0.panes().contains(&wanted) {
        return start;
    }
    (start.0, wanted)
}

/// El estado calculado de un paso. El «por revisar» lo añade `Workspace`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Health {
    /// No hay resultado que mirar, o el paso aún no existe.
    Pending,
    Done,
    Error,
}

/// El paso al que pertenece un código de diagnóstico. Un código que no está
/// en la tabla cae en las dimensiones principales: ningún aviso se pierde.
pub(crate) fn step_of_code(code: &str) -> Step {
    if code.starts_with("HM-PROJ-") {
        return Step::Point;
    }
    match code {
        // NPSHa y fluido.
        "HM-DES-006" | "HM-DES-007" | "HM-DES-009" | "HM-DES-010" | "HM-DES-011" | "HM-DES-012"
        | "HM-DES-018" | "HM-DES-022" => Step::Point,
        "HM-DES-027" => Step::Meridian,
        "HM-DES-036" | "HM-DES-050" => Step::BladeAngles,
        "HM-DES-051" => Step::BladeEdges,
        // Voluta y carcasa.
        "HM-DES-023" | "HM-DES-037" | "HM-DES-038" | "HM-DES-039" | "HM-DES-040" | "HM-DES-041"
        | "HM-DES-042" | "HM-DES-043" | "HM-DES-044" | "HM-DES-045" | "HM-DES-046"
        | "HM-DES-047" | "HM-DES-048" => Step::Volute,
        "HM-DES-029" | "HM-DES-030" | "HM-DES-031" => Step::Performance,
        _ => Step::Main,
    }
}

/// Los errores de las cajas cuentan contra el punto de diseño, que es donde
/// se escriben. El Reporte está hecho en cuanto hay diseño que reportar.
pub(crate) fn step_health(
    step: Step,
    outcome: Option<&Outcome>,
    errors: &FieldErrors,
    diagnostics: &[Diagnostic],
) -> Health {
    if step == Step::Report {
        // Sin resultado, o con las entradas en error (el resultado que queda es
        // el anterior), no hay reporte fiable; con errores de diseño, tampoco.
        return if outcome.is_none() || !errors.is_empty() {
            Health::Pending
        } else if diagnostics.iter().any(|diagnostic| diagnostic.is_error()) {
            Health::Error
        } else {
            Health::Done
        };
    }
    if outcome.is_none() {
        return if step == Step::Point && !errors.is_empty() {
            Health::Error
        } else {
            Health::Pending
        };
    }
    let failed = diagnostics
        .iter()
        .any(|diagnostic| diagnostic.is_error() && step_of_code(&diagnostic.code) == step);
    if failed { Health::Error } else { Health::Done }
}

/// (avisos, errores) del paso, para la descripción emergente.
pub(crate) fn step_counts(step: Step, diagnostics: &[Diagnostic]) -> (usize, usize) {
    let own = diagnostics
        .iter()
        .filter(|diagnostic| step_of_code(&diagnostic.code) == step);
    let warnings = own
        .clone()
        .filter(|diagnostic| diagnostic.severity == Severity::Warning)
        .count();
    (
        warnings,
        own.filter(|diagnostic| diagnostic.is_error()).count(),
    )
}

/// Uno o dos valores clave del paso. Sin resultado solo el punto de diseño
/// tiene algo que decir: lo escrito.
pub(crate) fn step_summary(step: Step, inputs: &Inputs, outcome: Option<&Outcome>) -> String {
    let typed = |text: &str| {
        let text = text.trim();
        if text.is_empty() { "—" } else { text }.to_string()
    };
    if step == Step::Point {
        return format!("{} · {}", typed(&inputs.q), typed(&inputs.h));
    }
    if step == Step::Report {
        return if outcome.is_some() {
            format!(
                "Ficha técnica · {} secciones",
                crate::report_doc::Selection::default().count()
            )
        } else {
            "—".to_string()
        };
    }
    let Some(outcome) = outcome else {
        return "—".to_string();
    };
    let result = &outcome.result;
    let mm = |meters: f64| format!("{:.0} mm", meters * 1000.0);
    match step {
        Step::Point | Step::Report => unreachable!("resueltos arriba"),
        Step::Main => format!("d₂ {} · nq {:.0}", mm(result.d2.si), result.nq),
        Step::Meridian => format!("d₁ {} · b₂ {}", mm(result.d1.si), mm(result.b2.si)),
        Step::BladeAngles => format!(
            "β₁ {:.0}° · β₂ {:.0}°",
            result.beta1b.to_degrees(),
            result.selection.beta2_deg
        ),
        Step::BladeEdges => match result.blade_edge_thickness {
            Some((inlet, outlet)) => {
                format!("e₀ {:.1} · e₁ {:.1} mm", inlet * 1000.0, outlet * 1000.0)
            }
            None => "e de Gülich".to_string(),
        },
        Step::Volute => match &outcome.geometry {
            Ok(geometry) => format!("R₃ {}", mm(geometry.outlet.cutwater_radius)),
            Err(_) => "—".to_string(),
        },
        Step::Performance => format!(
            "η {:.1} % · NPSHr {:.1} m",
            result.eta * 100.0,
            result.npshr_design.si
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Inputs;
    use hm_core::Severity;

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
        assert_eq!(
            Step::Meridian.panes(),
            [Pane::Meridian, Pane::Model3d, Pane::Readings]
        );
        // Las gráficas del canal ya no son pestaña: son una herramienta del meridiano.
        assert_eq!(Pane::from_key("graphs"), None);
        assert_eq!(Pane::from_key("readings"), Some(Pane::Readings));
        assert_eq!(Step::Main.panes(), [Pane::Values, Pane::Model3d]);
        assert_eq!(
            Step::BladeAngles.panes(),
            [Pane::Beta, Pane::Planform, Pane::Model3d, Pane::Readings]
        );
        assert_eq!(Step::Performance.panes(), [Pane::Curves]);
        assert_eq!(Step::Report.panes(), [Pane::Preview]);
    }

    #[test]
    fn blade_angles_tabs_are_beta_planform_3d_readings() {
        assert_eq!(
            Step::BladeAngles.panes(),
            [Pane::Beta, Pane::Planform, Pane::Model3d, Pane::Readings]
        );
    }

    #[test]
    fn blade_edges_tabs_are_thickness_profile_3d_readings() {
        assert_eq!(
            Step::BladeEdges.panes(),
            [
                Pane::Thickness,
                Pane::Profile,
                Pane::Model3d,
                Pane::Readings
            ]
        );
    }

    #[test]
    fn profile_pane_has_its_key_and_label() {
        assert_eq!(Pane::Profile.label(), "Perfil");
        assert_eq!(Pane::Profile.key(), "profile");
        assert_eq!(Pane::from_key("profile"), Some(Pane::Profile));
    }

    #[test]
    fn hmf_view_profile_selects_the_profile_pane_in_step_5() {
        assert_eq!(
            start_from_env(Some("5"), None, Some("profile")),
            (Step::BladeEdges, Pane::Profile)
        );
    }

    #[test]
    fn profile_pane_outside_step_5_falls_back_to_the_first_pane() {
        assert_eq!(
            view_from_env(Step::BladeAngles, Some("profile")),
            Pane::Beta
        );
        assert_eq!(
            view_from_env(Step::Meridian, Some("profile")),
            Pane::Meridian
        );
    }

    #[test]
    fn hmf_chart_profile_still_selects_the_profile() {
        let start = (Step::BladeEdges, Pane::Thickness);
        assert_eq!(
            with_chart(start, None, Some("profile")),
            (Step::BladeEdges, Pane::Profile)
        );
        assert_eq!(
            with_chart((Step::BladeEdges, Pane::Profile), None, Some("thickness")),
            (Step::BladeEdges, Pane::Thickness)
        );
        assert_eq!(
            with_chart((Step::BladeAngles, Pane::Planform), None, Some("beta")),
            (Step::BladeAngles, Pane::Beta)
        );
    }

    #[test]
    fn hmf_chart_never_overrides_hmf_view_nor_leaves_the_step() {
        let start = (Step::BladeEdges, Pane::Model3d);
        assert_eq!(with_chart(start, Some("model3d"), Some("profile")), start);
        // Un gráfico que no es de este paso no cambia nada.
        let meridian = (Step::Meridian, Pane::Meridian);
        assert_eq!(with_chart(meridian, None, Some("profile")), meridian);
        assert_eq!(with_chart(meridian, None, Some("nada")), meridian);
        assert_eq!(with_chart(meridian, None, None), meridian);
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

    fn diagnostic(severity: Severity, code: &str) -> Diagnostic {
        Diagnostic {
            severity,
            code: code.into(),
            message: String::new(),
            hint: None,
        }
    }

    fn outcome() -> Outcome {
        crate::model::compute(&Inputs::default(), &crate::model::Basis::default()).unwrap()
    }

    fn field_error() -> FieldErrors {
        vec![(crate::model::Field::Q, "mal".to_string())]
    }

    #[test]
    fn every_registered_code_has_a_step() {
        // Los que caen en el paso 2 sin tabla propia, a propósito.
        let to_main = ["HM-DES-049"];
        for info in hm_core::CODES {
            if info.code.starts_with("HM-DES-") && step_of_code(info.code) == Step::Main {
                // Cualquier código nuevo que caiga aquí tiene que decidirse a mano.
                let known = [
                    "HM-DES-001",
                    "HM-DES-002",
                    "HM-DES-003",
                    "HM-DES-004",
                    "HM-DES-005",
                    "HM-DES-008",
                    "HM-DES-013",
                    "HM-DES-014",
                    "HM-DES-015",
                    "HM-DES-016",
                    "HM-DES-017",
                    "HM-DES-019",
                    "HM-DES-020",
                    "HM-DES-021",
                    "HM-DES-024",
                    "HM-DES-025",
                    "HM-DES-026",
                    "HM-DES-028",
                    "HM-DES-032",
                    "HM-DES-033",
                    "HM-DES-034",
                    "HM-DES-035",
                ];
                assert!(
                    to_main.contains(&info.code) || known.contains(&info.code),
                    "{} cae en el paso 2 sin decidirlo",
                    info.code
                );
            }
        }
        assert_eq!(step_of_code("HM-DES-007"), Step::Point);
        assert_eq!(step_of_code("HM-DES-027"), Step::Meridian);
        assert_eq!(step_of_code("HM-DES-036"), Step::BladeAngles);
        assert_eq!(step_of_code("HM-DES-051"), Step::BladeEdges);
        assert_eq!(step_of_code("HM-DES-041"), Step::Volute);
        assert_eq!(step_of_code("HM-DES-029"), Step::Performance);
        assert_eq!(step_of_code("HM-DES-001"), Step::Main);
    }

    #[test]
    fn unknown_code_goes_to_main() {
        assert_eq!(step_of_code("HM-XXX-999"), Step::Main);
        assert_eq!(step_of_code("HM-DES-999"), Step::Main);
        assert_eq!(step_of_code("HM-PROJ-014"), Step::Point);
    }

    #[test]
    fn without_result_only_the_point_can_be_an_error() {
        for step in Step::ALL {
            assert_eq!(step_health(step, None, &vec![], &[]), Health::Pending);
        }
        let errors = field_error();
        assert_eq!(step_health(Step::Point, None, &errors, &[]), Health::Error);
        assert_eq!(step_health(Step::Main, None, &errors, &[]), Health::Pending);
    }

    #[test]
    fn worst_diagnostic_of_the_step_decides() {
        let outcome = outcome();
        let diagnostics = [
            diagnostic(Severity::Warning, "HM-DES-036"),
            diagnostic(Severity::Error, "HM-DES-027"),
        ];
        let health = |step| step_health(step, Some(&outcome), &vec![], &diagnostics);
        assert_eq!(health(Step::Meridian), Health::Error);
        assert_eq!(health(Step::BladeAngles), Health::Done);
        assert_eq!(health(Step::Point), Health::Done);
    }

    #[test]
    fn info_and_warning_do_not_change_health() {
        let outcome = outcome();
        let diagnostics = [
            diagnostic(Severity::Info, "HM-DES-050"),
            diagnostic(Severity::Warning, "HM-DES-050"),
        ];
        assert_eq!(
            step_health(Step::BladeAngles, Some(&outcome), &vec![], &diagnostics),
            Health::Done
        );
    }

    #[test]
    fn report_is_done_with_a_design_and_pending_without() {
        let outcome = outcome();
        assert_eq!(
            step_health(Step::Report, Some(&outcome), &vec![], &[]),
            Health::Done
        );
        assert_eq!(
            step_health(Step::Report, None, &vec![], &[]),
            Health::Pending
        );
    }

    #[test]
    fn report_is_pending_with_input_errors_and_error_with_design_errors() {
        let outcome = outcome();
        let input_errors = vec![(crate::model::Field::Q, "mal".to_string())];
        assert_eq!(
            step_health(Step::Report, Some(&outcome), &input_errors, &[]),
            Health::Pending
        );
        let failing = [diagnostic(Severity::Error, "HM-DES-023")];
        assert_eq!(
            step_health(Step::Report, Some(&outcome), &vec![], &failing),
            Health::Error
        );
        let warning = [diagnostic(Severity::Warning, "HM-DES-041")];
        assert_eq!(
            step_health(Step::Report, Some(&outcome), &vec![], &warning),
            Health::Done
        );
    }

    #[test]
    fn counts_split_warnings_and_errors_by_step() {
        let diagnostics = [
            diagnostic(Severity::Warning, "HM-DES-041"),
            diagnostic(Severity::Warning, "HM-DES-042"),
            diagnostic(Severity::Error, "HM-DES-023"),
            diagnostic(Severity::Info, "HM-DES-043"),
        ];
        assert_eq!(step_counts(Step::Volute, &diagnostics), (2, 1));
        assert_eq!(step_counts(Step::Meridian, &diagnostics), (0, 0));
    }

    #[test]
    fn summary_without_result_only_the_point_speaks() {
        let inputs = Inputs {
            q: "1060 gpm".into(),
            h: "120 ft".into(),
            ..Inputs::default()
        };
        assert_eq!(
            step_summary(Step::Point, &inputs, None),
            "1060 gpm · 120 ft"
        );
        for step in [
            Step::Main,
            Step::Meridian,
            Step::BladeAngles,
            Step::BladeEdges,
            Step::Volute,
            Step::Performance,
        ] {
            assert_eq!(step_summary(step, &inputs, None), "—");
        }
        assert_eq!(step_summary(Step::Report, &inputs, None), "—");
    }

    #[test]
    fn the_report_summary_counts_its_sections() {
        let outcome = outcome();
        assert_eq!(
            step_summary(Step::Report, &Inputs::default(), Some(&outcome)),
            "Ficha técnica · 5 secciones"
        );
    }

    #[test]
    fn summaries_give_the_essentials_of_each_step() {
        let outcome = outcome();
        let inputs = Inputs {
            q: "1 m3/h".into(),
            h: "2 m".into(),
            ..Inputs::default()
        };
        for step in Step::ALL {
            let text = step_summary(step, &inputs, Some(&outcome));
            assert!(!text.is_empty() && text != "—", "{step:?}: {text:?}");
        }
        assert!(step_summary(Step::Main, &inputs, Some(&outcome)).contains("mm"));
        assert!(step_summary(Step::Performance, &inputs, Some(&outcome)).contains('%'));
    }
}
