//! Avisos del diseño: los vigentes, los recuentos de la barra y las notas que
//! acompañan al modal de avisos.

use hm_core::{Diagnostic, Severity};

use crate::App;
use crate::model::{self, Outcome};

/// Los avisos que se enseñan: los del archivo sustituyen a los de `compute`
/// hasta que cambia una caja. Sumarlos repetiría los del método actual.
fn shown<'a>(app: &'a App, outcome: &'a Outcome) -> (&'a [Diagnostic], bool) {
    match app.session.opened_diagnostics.as_ref() {
        Some(from_file) => (from_file, true),
        None => (&outcome.diagnostics, false),
    }
}

fn count(diagnostics: &[Diagnostic], severity: Severity) -> usize {
    diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.severity == severity)
        .count()
}

/// Los avisos vigentes, para el estado de cada paso; sin resultado, ninguno.
pub(super) fn current(app: &App) -> &[Diagnostic] {
    match &app.outcome {
        Some(outcome) => shown(app, outcome).0,
        None => &[],
    }
}

/// (avisos, errores) de lo que se enseña; sin resultado, (0, 0).
pub(super) fn counts(app: &App) -> (usize, usize) {
    let Some(outcome) = &app.outcome else {
        return (0, 0);
    };
    let (diagnostics, _) = shown(app, outcome);
    (
        count(diagnostics, Severity::Warning),
        count(diagnostics, Severity::Error) + count(diagnostics, Severity::Blocking),
    )
}

/// Una nota que no es un diagnóstico del cálculo (archivo, sesión, módulo
/// ausente) pero que el usuario tiene que ver. `error` la pinta como error.
pub(crate) struct Note {
    pub(crate) text: String,
    pub(crate) error: bool,
}

/// Las notas del archivo y de la sesión, el aviso de «Reelegir» y los módulos
/// del cálculo que no están disponibles (solo si los avisos no vienen de un
/// archivo: entonces esos módulos no se han calculado).
pub(super) fn notes(app: &App) -> Vec<Note> {
    let mut out = Vec::new();
    if let Some(text) = app.session.migration_note() {
        out.push(Note { text, error: false });
    }
    if let Some(text) = app.session.panel_notice() {
        out.push(Note {
            text: text.to_string(),
            error: true,
        });
    }
    let Some(outcome) = &app.outcome else {
        return out;
    };
    if outcome.reselect_hint {
        out.push(Note {
            text: model::RESELECT_HINT.to_string(),
            error: false,
        });
    }
    if !shown(app, outcome).1 {
        for (name, error) in [
            ("geometría", outcome.geometry.as_ref().err()),
            ("mecánica", outcome.mechanics.as_ref().err()),
            ("viscosidad", outcome.viscous.as_ref().err()),
        ] {
            if let Some(error) = error {
                out.push(Note {
                    text: format!("{name} no disponible: {error}"),
                    error: false,
                });
            }
        }
    }
    out
}

/// Lo que el modal de avisos necesita del diseño.
pub(super) fn content(app: &App) -> crate::warnings::Content<'_> {
    crate::warnings::Content {
        has_design: app.outcome.is_some(),
        diagnostics: current(app),
        notes: notes(app),
        status: crate::steps::Step::ALL.map(|step| crate::step_rail::status_of(app, step)),
    }
}
