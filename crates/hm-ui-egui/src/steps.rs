//! Pasos del proceso de diseño y su estado.
//!
//! Todo aquí es lógica pura, sin pintar: la tabla código→paso, la salud de
//! cada paso y la lista de valores editados a mano.

use hm_core::{Diagnostic, Severity};
use hm_project::Meridian;

use crate::model::{FieldErrors, Inputs, Outcome};

/// Un paso del proceso, en el orden del cálculo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    Point,
    Main,
    Meridian,
    Blade,
    Plan,
    Performance,
}

impl Step {
    pub(crate) const ALL: [Step; 6] = [
        Step::Point,
        Step::Main,
        Step::Meridian,
        Step::Blade,
        Step::Plan,
        Step::Performance,
    ];

    pub(crate) fn title(self) -> &'static str {
        match self {
            Step::Point => "Punto de diseño",
            Step::Main => "Dimensiones principales",
            Step::Meridian => "Meridiano",
            Step::Blade => "Álabe β(r)",
            Step::Plan => "Planta y voluta",
            Step::Performance => "Prestaciones",
        }
    }

    /// Identificador estable para comandos, `HMF_TAB` y scripts.
    pub(crate) fn id(self) -> &'static str {
        match self {
            Step::Point => "point",
            Step::Main => "main",
            Step::Meridian => "meridian",
            Step::Blade => "blade",
            Step::Plan => "plan",
            Step::Performance => "performance",
        }
    }

    /// El paso de un identificador, con los alias antiguos de `HMF_TAB`.
    pub(crate) fn from_id(id: &str) -> Option<Self> {
        match id {
            "point" => Some(Step::Point),
            "main" | "summary" => Some(Step::Main),
            "meridian" => Some(Step::Meridian),
            "blade" | "geometry" | "alabe" => Some(Step::Blade),
            "plan" => Some(Step::Plan),
            "performance" | "curves" | "prestaciones" => Some(Step::Performance),
            _ => None,
        }
    }
}

/// Valor de `HMF_TAB` → paso. Los nombres de las pestañas antiguas siguen
/// valiendo; sin variable (o con un valor desconocido) abre las dimensiones
/// principales, como antes abría el Resumen.
pub(crate) fn step_from_env(value: Option<&str>) -> Step {
    value.and_then(Step::from_id).unwrap_or(Step::Main)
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
        "HM-DES-027" | "HM-DES-051" => Step::Meridian,
        "HM-DES-036" | "HM-DES-050" => Step::Blade,
        "HM-DES-023" | "HM-DES-024" | "HM-DES-037" | "HM-DES-038" | "HM-DES-039" | "HM-DES-040"
        | "HM-DES-041" | "HM-DES-042" | "HM-DES-043" | "HM-DES-044" | "HM-DES-045"
        | "HM-DES-046" | "HM-DES-047" | "HM-DES-048" => Step::Plan,
        "HM-DES-029" | "HM-DES-030" | "HM-DES-031" => Step::Performance,
        _ => Step::Main,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Health {
    /// No hay resultado que mirar (entradas inválidas).
    NoData,
    Ok,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StepState {
    pub health: Health,
    /// Nombres de lo editado a mano que afecta a este paso.
    pub manual: Vec<String>,
    pub warnings: usize,
    pub errors: usize,
}

/// Lo que el usuario fijó a mano y afecta al paso (no a dónde se escribe).
pub(crate) fn manual_values(step: Step, inputs: &Inputs) -> Vec<String> {
    let filled = |text: &str| !text.trim().is_empty();
    let mut names: Vec<&str> = Vec::new();
    match step {
        Step::Point => {
            if filled(&inputs.eta_m) {
                names.push("ηm");
            }
        }
        Step::Main => {
            for (text, name) in [
                (&inputs.phi, "φ"),
                (&inputs.blade_count, "Z"),
                (&inputs.beta2, "β2"),
                (&inputs.roughness, "rugosidad"),
                (&inputs.incidence, "incidencia"),
            ] {
                if filled(text) {
                    names.push(name);
                }
            }
        }
        Step::Meridian => {
            if inputs.meridian != Meridian::default() {
                names.push("contorno del meridiano");
            }
        }
        Step::Blade => {
            if filled(&inputs.beta_bow1) || filled(&inputs.beta_bow2) {
                names.push("desviación de β");
            }
        }
        Step::Plan => {
            if inputs.casing.is_some() {
                names.push("carcasa");
            }
        }
        Step::Performance => {}
    }
    names.into_iter().map(String::from).collect()
}

/// `diagnostics` es `None` si no hay resultado. Los errores de las cajas
/// cuentan contra el punto de diseño, que es donde se escriben.
pub(crate) fn step_state(
    step: Step,
    inputs: &Inputs,
    field_errors: &FieldErrors,
    diagnostics: Option<&[Diagnostic]>,
) -> StepState {
    let manual = manual_values(step, inputs);
    let Some(diagnostics) = diagnostics else {
        return StepState {
            health: Health::NoData,
            manual,
            warnings: 0,
            errors: 0,
        };
    };
    let own = || {
        diagnostics
            .iter()
            .filter(move |diagnostic| step_of_code(&diagnostic.code) == step)
    };
    let mut errors = own().filter(|diagnostic| diagnostic.is_error()).count();
    if step == Step::Point && !field_errors.is_empty() {
        errors += 1;
    }
    let warnings = own()
        .filter(|diagnostic| diagnostic.severity == Severity::Warning)
        .count();
    let health = if errors > 0 {
        Health::Error
    } else if warnings > 0 {
        Health::Warning
    } else {
        Health::Ok
    };
    StepState {
        health,
        manual,
        warnings,
        errors,
    }
}

/// Una línea con lo esencial del paso, para el panel de pasos. Sin
/// resultado solo el punto de diseño tiene algo que decir: lo escrito.
pub(crate) fn step_summary(step: Step, inputs: &Inputs, outcome: Option<&Outcome>) -> String {
    let typed = |text: &str| {
        let text = text.trim();
        if text.is_empty() { "—" } else { text }.to_string()
    };
    if step == Step::Point {
        return format!("{} · {}", typed(&inputs.q), typed(&inputs.h));
    }
    let Some(outcome) = outcome else {
        return "sin datos".to_string();
    };
    let result = &outcome.result;
    let mm = |meters: f64| format!("{:.0} mm", meters * 1000.0);
    match step {
        Step::Point => unreachable!("resuelto arriba"),
        Step::Main => format!("d2 {} · b2 {}", mm(result.d2.si), mm(result.b2.si)),
        Step::Meridian => format!("d1 {} · b1 {}", mm(result.d1.si), mm(result.b1.si)),
        Step::Blade => format!(
            "β1 {:.0}° · β2 {:.0}°",
            result.beta1b.to_degrees(),
            result.selection.beta2_deg
        ),
        Step::Plan => format!("Z {}", result.selection.blade_count),
        Step::Performance => format!(
            "P eje {:.1} kW · η {:.1} %",
            result.p_shaft.si / 1000.0,
            result.eta * 100.0
        ),
    }
}

/// El texto de la descripción emergente: dice con palabras lo que el icono
/// y el color dicen sin ellas.
pub(crate) fn step_tooltip(step: Step, state: &StepState) -> String {
    let mut text = match state.health {
        Health::NoData => format!("{}: sin datos (corrige las entradas)", step.title()),
        _ if state.errors + state.warnings == 0 => format!("{}: sin avisos", step.title()),
        _ => {
            let mut parts = Vec::new();
            if state.errors > 0 {
                parts.push(format!(
                    "{} {}",
                    state.errors,
                    if state.errors == 1 {
                        "error"
                    } else {
                        "errores"
                    }
                ));
            }
            if state.warnings > 0 {
                parts.push(format!(
                    "{} {}",
                    state.warnings,
                    if state.warnings == 1 {
                        "aviso"
                    } else {
                        "avisos"
                    }
                ));
            }
            format!("{}: {}", step.title(), parts.join(", "))
        }
    };
    if !state.manual.is_empty() {
        text.push_str(&format!(" · editado a mano: {}", state.manual.join(", ")));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diagnostic(severity: Severity, code: &str) -> Diagnostic {
        Diagnostic {
            severity,
            code: code.into(),
            message: String::new(),
            hint: None,
        }
    }

    #[test]
    fn every_registered_code_has_a_step() {
        for info in hm_core::CODES {
            let _ = step_of_code(info.code);
        }
        assert_eq!(step_of_code("HM-DES-007"), Step::Point);
        assert_eq!(step_of_code("HM-DES-051"), Step::Meridian);
        assert_eq!(step_of_code("HM-DES-036"), Step::Blade);
        assert_eq!(step_of_code("HM-DES-041"), Step::Plan);
        assert_eq!(step_of_code("HM-DES-029"), Step::Performance);
        assert_eq!(step_of_code("HM-DES-001"), Step::Main);
    }

    #[test]
    fn unknown_code_goes_to_main() {
        assert_eq!(step_of_code("HM-DES-999"), Step::Main);
        assert_eq!(step_of_code("HM-PROJ-014"), Step::Point);
    }

    #[test]
    fn without_result_the_state_is_no_data() {
        let state = step_state(Step::Meridian, &Inputs::default(), &vec![], None);
        assert_eq!(state.health, Health::NoData);
    }

    #[test]
    fn worst_diagnostic_of_the_step_decides() {
        let diagnostics = [
            diagnostic(Severity::Warning, "HM-DES-036"),
            diagnostic(Severity::Error, "HM-DES-007"),
        ];
        let state = |step| step_state(step, &Inputs::default(), &vec![], Some(&diagnostics));
        assert_eq!(state(Step::Blade).health, Health::Warning);
        assert_eq!(state(Step::Blade).warnings, 1);
        assert_eq!(state(Step::Point).health, Health::Error);
        assert_eq!(state(Step::Point).errors, 1);
        assert_eq!(state(Step::Meridian).health, Health::Ok);
    }

    #[test]
    fn info_does_not_change_health() {
        let diagnostics = [diagnostic(Severity::Info, "HM-DES-051")];
        let state = step_state(
            Step::Meridian,
            &Inputs::default(),
            &vec![],
            Some(&diagnostics),
        );
        assert_eq!(state.health, Health::Ok);
    }

    #[test]
    fn field_errors_mark_the_point_step() {
        let errors: FieldErrors = vec![(crate::model::Field::Q, "mal".into())];
        let state = |step| step_state(step, &Inputs::default(), &errors, Some(&[]));
        assert_eq!(state(Step::Point).health, Health::Error);
        assert_eq!(state(Step::Main).health, Health::Ok);
    }

    #[test]
    fn manual_values_are_listed_per_step() {
        let mut inputs = Inputs {
            phi: "0.08".into(),
            beta_bow1: "6 deg".into(),
            ..Inputs::default()
        };
        assert_eq!(manual_values(Step::Main, &inputs), ["φ"]);
        assert_eq!(manual_values(Step::Blade, &inputs), ["desviación de β"]);
        assert!(manual_values(Step::Meridian, &inputs).is_empty());
        inputs.meridian.hub_diameter = "20 mm".into();
        assert!(!manual_values(Step::Meridian, &inputs).is_empty());
    }

    #[test]
    fn summaries_give_the_essentials_of_each_step() {
        let inputs = Inputs::default();
        let outcome = crate::model::compute(&inputs, &crate::model::Basis::default()).unwrap();
        let line = |step| step_summary(step, &inputs, Some(&outcome));
        assert!(line(Step::Main).starts_with("d2 ") && line(Step::Main).contains("b2 "));
        assert!(line(Step::Blade).contains("β1") && line(Step::Blade).contains("β2"));
        assert!(line(Step::Plan).starts_with("Z "));
        assert!(line(Step::Performance).contains("kW"));
    }

    #[test]
    fn summary_without_result_only_the_point_speaks() {
        let inputs = Inputs {
            q: "1060 gpm".into(),
            h: "".into(),
            ..Inputs::default()
        };
        assert_eq!(step_summary(Step::Point, &inputs, None), "1060 gpm · —");
        assert_eq!(step_summary(Step::Main, &inputs, None), "sin datos");
    }

    #[test]
    fn env_aliases_keep_working() {
        assert_eq!(step_from_env(Some("curves")), Step::Performance);
        assert_eq!(step_from_env(Some("geometry")), Step::Blade);
        assert_eq!(step_from_env(Some("meridian")), Step::Meridian);
        assert_eq!(step_from_env(Some("point")), Step::Point);
        assert_eq!(step_from_env(None), Step::Main);
        assert_eq!(step_from_env(Some("xx")), Step::Main);
    }

    #[test]
    fn tooltip_names_counts_and_manual_values() {
        let state = StepState {
            health: Health::Warning,
            manual: vec!["φ".into()],
            warnings: 2,
            errors: 0,
        };
        let text = step_tooltip(Step::Main, &state);
        assert!(text.contains("2 avisos") && text.contains("φ"), "{text}");
        let clean = StepState {
            health: Health::Ok,
            manual: vec![],
            warnings: 0,
            errors: 0,
        };
        assert!(step_tooltip(Step::Main, &clean).contains("sin avisos"));
    }
}
