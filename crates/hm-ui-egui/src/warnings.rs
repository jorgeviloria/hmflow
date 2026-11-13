//! Los avisos del diseño para el modal «Avisos»: pestañas por gravedad y filas
//! ordenadas por paso. Todo aquí es lógica pura, sin pintar.

use hm_core::{Diagnostic, Severity};

use crate::steps::{Step, step_of_code};

/// Las pestañas del modal, de menos a más grave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tab {
    Warnings,
    Info,
    Errors,
}

impl Tab {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Tab::Warnings => "Avisos",
            Tab::Info => "Informativos",
            Tab::Errors => "Errores",
        }
    }

    /// La pestaña de una gravedad: los bloqueantes cuentan como errores.
    pub(crate) fn of(severity: Severity) -> Tab {
        match severity {
            Severity::Error | Severity::Blocking => Tab::Errors,
            Severity::Warning => Tab::Warnings,
            Severity::Info => Tab::Info,
        }
    }
}

/// Una fila del modal: a qué paso pertenece, qué pasa y qué hacer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row<'a> {
    pub(crate) step: Step,
    pub(crate) code: &'a str,
    pub(crate) message: &'a str,
    pub(crate) hint: Option<&'a str>,
}

/// Las filas de una pestaña, por paso (1→8) y luego por código.
pub(crate) fn rows(diagnostics: &[Diagnostic], tab: Tab) -> Vec<Row<'_>> {
    let mut out: Vec<Row<'_>> = diagnostics
        .iter()
        .filter(|diagnostic| Tab::of(diagnostic.severity) == tab)
        .map(|diagnostic| Row {
            step: step_of_code(&diagnostic.code),
            code: &diagnostic.code,
            message: &diagnostic.message,
            hint: diagnostic.hint.as_deref(),
        })
        .collect();
    out.sort_by(|a, b| (a.step.number(), a.code).cmp(&(b.step.number(), b.code)));
    out
}

/// Cuántas filas tiene cada pestaña, en el orden Avisos, Informativos, Errores.
pub(crate) fn tab_counts(diagnostics: &[Diagnostic]) -> [usize; 3] {
    [Tab::Warnings, Tab::Info, Tab::Errors].map(|tab| rows(diagnostics, tab).len())
}

/// La pestaña que se abre sola: la más grave que tenga filas.
pub(crate) fn default_tab(diagnostics: &[Diagnostic]) -> Tab {
    let [warnings, info, errors] = tab_counts(diagnostics);
    if errors > 0 {
        Tab::Errors
    } else if warnings > 0 {
        Tab::Warnings
    } else if info > 0 {
        Tab::Info
    } else {
        Tab::Warnings
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sin `Diagnostic::new`: este comprueba el registro de códigos y aquí
    /// hace falta también un código que no existe.
    fn diagnostic(severity: Severity, code: &str, hint: Option<&str>) -> Diagnostic {
        Diagnostic {
            severity,
            code: code.to_string(),
            message: format!("mensaje de {code}"),
            hint: hint.map(str::to_string),
        }
    }

    #[test]
    fn tab_of_severity_groups_blocking_with_error() {
        assert_eq!(Tab::of(Severity::Blocking), Tab::Errors);
        assert_eq!(Tab::of(Severity::Error), Tab::Errors);
        assert_eq!(Tab::of(Severity::Warning), Tab::Warnings);
        assert_eq!(Tab::of(Severity::Info), Tab::Info);
        assert_eq!(Tab::Errors.label(), "Errores");
    }

    #[test]
    fn rows_are_ordered_by_step_then_code() {
        let all = [
            diagnostic(Severity::Warning, "HM-DES-036", None),
            diagnostic(Severity::Warning, "HM-DES-027", None),
            diagnostic(Severity::Warning, "HM-PROJ-014", None),
            diagnostic(Severity::Warning, "HM-DES-050", None),
        ];
        let codes: Vec<&str> = rows(&all, Tab::Warnings)
            .iter()
            .map(|row| row.code)
            .collect();
        // Punto (1), Meridiano (3), y los dos del álabe (4) por código.
        assert_eq!(
            codes,
            ["HM-PROJ-014", "HM-DES-027", "HM-DES-036", "HM-DES-050"]
        );
    }

    #[test]
    fn rows_keep_the_hint_and_drop_none() {
        let all = [
            diagnostic(Severity::Info, "HM-DES-017", Some("reduce ψ")),
            diagnostic(Severity::Info, "HM-DES-035", None),
            diagnostic(Severity::Error, "HM-DES-001", None),
        ];
        let info = rows(&all, Tab::Info);
        assert_eq!(info.len(), 2);
        assert_eq!(info[0].hint, Some("reduce ψ"));
        assert_eq!(info[1].hint, None);
        assert_eq!(info[0].message, "mensaje de HM-DES-017");
    }

    #[test]
    fn an_unknown_code_lands_in_main_without_panic() {
        let all = [diagnostic(Severity::Warning, "HM-XXX-999", None)];
        let found = rows(&all, Tab::Warnings);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].step, Step::Main);
    }

    #[test]
    fn default_tab_prefers_errors_then_warnings_then_info() {
        let info = diagnostic(Severity::Info, "HM-DES-017", None);
        let warning = diagnostic(Severity::Warning, "HM-DES-035", None);
        let blocking = diagnostic(Severity::Blocking, "HM-DES-001", None);
        assert_eq!(default_tab(&[]), Tab::Warnings);
        assert_eq!(default_tab(std::slice::from_ref(&info)), Tab::Info);
        assert_eq!(default_tab(&[info.clone(), warning.clone()]), Tab::Warnings);
        assert_eq!(default_tab(&[info, warning, blocking]), Tab::Errors);
    }

    #[test]
    fn tab_counts_match_rows() {
        let all = [
            diagnostic(Severity::Warning, "HM-DES-035", None),
            diagnostic(Severity::Info, "HM-DES-017", None),
            diagnostic(Severity::Info, "HM-DES-006", None),
            diagnostic(Severity::Error, "HM-DES-001", None),
            diagnostic(Severity::Blocking, "HM-DES-002", None),
        ];
        assert_eq!(tab_counts(&all), [1, 2, 2]);
    }
}
