//! Avisos del diseño: el cuerpo del modal provisional de avisos y los
//! recuentos de la barra.

use eframe::egui;
use egui::RichText;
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

/// Las notas del archivo y de la sesión: no son avisos del cálculo, pero el
/// usuario tiene que verlas.
fn notices(ui: &mut egui::Ui, app: &App) {
    if let Some(note) = app.session.migration_note() {
        ui.label(RichText::new(note).color(ui.visuals().warn_fg_color));
    }
    if let Some(notice) = app.session.panel_notice() {
        ui.label(RichText::new(notice).color(ui.visuals().error_fg_color));
    }
}

fn counts_label(ui: &mut egui::Ui, diagnostics: &[Diagnostic]) {
    let errors = count(diagnostics, Severity::Error) + count(diagnostics, Severity::Blocking);
    let text = RichText::new(format!(
        "{errors} errores · {} avisos · {} informativos",
        count(diagnostics, Severity::Warning),
        count(diagnostics, Severity::Info)
    ));
    ui.label(if errors > 0 {
        text.color(ui.visuals().error_fg_color)
    } else {
        text
    });
}

fn list(ui: &mut egui::Ui, outcome: &Outcome, diagnostics: &[Diagnostic], from_file: bool) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        if !from_file {
            for (name, error) in [
                ("geometría", outcome.geometry.as_ref().err()),
                ("mecánica", outcome.mechanics.as_ref().err()),
                ("viscosidad", outcome.viscous.as_ref().err()),
            ] {
                if let Some(error) = error {
                    ui.label(
                        RichText::new(format!("{name} no disponible: {error}"))
                            .color(ui.visuals().warn_fg_color),
                    );
                }
            }
        }
        for diagnostic in diagnostics {
            let color = match diagnostic.severity {
                Severity::Error | Severity::Blocking => ui.visuals().error_fg_color,
                Severity::Warning => ui.visuals().warn_fg_color,
                Severity::Info => ui.visuals().weak_text_color(),
            };
            ui.label(
                RichText::new(format!("{}  {}", diagnostic.code, diagnostic.message)).color(color),
            );
            if let Some(hint) = &diagnostic.hint {
                ui.label(RichText::new(format!("    → {hint}")).small().weak());
            }
        }
    });
}

/// Todo el contenido de los avisos, siempre desplegado, para el modal.
pub(super) fn diagnostics_body(ui: &mut egui::Ui, app: &App) {
    notices(ui, app);
    let Some(outcome) = &app.outcome else {
        ui.label("Sin diseño todavía: corrige las entradas.");
        return;
    };
    if outcome.reselect_hint {
        ui.label(RichText::new(model::RESELECT_HINT).color(ui.visuals().warn_fg_color));
    }
    let (diagnostics, from_file) = shown(app, outcome);
    counts_label(ui, diagnostics);
    ui.separator();
    list(ui, outcome, diagnostics, from_file);
}
