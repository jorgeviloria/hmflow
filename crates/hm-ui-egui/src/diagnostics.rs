//! Panel de avisos del diseño.

use eframe::egui;
use egui::RichText;
use hm_core::Severity;

use crate::App;
use crate::model;

/// «1 error», «3 avisos»…: el texto completo de un recuento, para el tooltip.
fn count_label(severity: Severity, number: usize) -> String {
    let (one, many) = match severity {
        Severity::Error | Severity::Blocking => ("error", "errores"),
        Severity::Warning => ("aviso", "avisos"),
        Severity::Info => ("informativo", "informativos"),
    };
    format!("{number} {}", if number == 1 { one } else { many })
}

/// El panel de avisos va plegado: solo la fila con los recuentos, para dejar
/// el alto a los dibujos. Se abre con la flecha; los errores no se ocultan
/// del todo, porque el recuento se pone en rojo.
pub(super) fn diagnostics_panel(ui: &mut egui::Ui, app: &App) {
    let open_id = egui::Id::unique("diagnostics_open");
    let open: bool = ui.data(|data| data.get_temp(open_id)).unwrap_or(false);
    egui::Panel::bottom("diagnostics")
        .resizable(open)
        .default_size(150.0)
        .show(ui, |ui| {
            if let Some(note) = app.session.migration_note() {
                ui.label(RichText::new(note).color(ui.visuals().warn_fg_color));
            }
            if let Some(notice) = app.session.panel_notice() {
                ui.label(RichText::new(notice).color(ui.visuals().error_fg_color));
            }
            let Some(outcome) = &app.outcome else {
                return;
            };
            if outcome.reselect_hint {
                ui.label(RichText::new(model::RESELECT_HINT).color(ui.visuals().warn_fg_color));
            }
            // Los avisos del archivo sustituyen a los de `compute` hasta que
            // cambia una caja. Sumarlos repetiría los del método actual.
            let from_file = app.session.opened_diagnostics.as_ref();
            let diagnostics = from_file.unwrap_or(&outcome.diagnostics);
            let count = |severity: Severity| {
                diagnostics
                    .iter()
                    .filter(|diagnostic| diagnostic.severity == severity)
                    .count()
            };
            let errors = count(Severity::Error) + count(Severity::Blocking);
            ui.horizontal(|ui| {
                let arrow = if open { "▾" } else { "▸" };
                if ui
                    .button(RichText::new(format!("{arrow} Avisos")).strong())
                    .on_hover_text("Mostrar u ocultar los avisos")
                    .clicked()
                {
                    ui.data_mut(|data| data.insert_temp(open_id, !open));
                }
                let weak = ui.visuals().weak_text_color();
                let counts = [
                    (
                        crate::icons::ERROR,
                        Severity::Error,
                        errors,
                        ui.visuals().error_fg_color,
                    ),
                    (
                        crate::icons::WARNING,
                        Severity::Warning,
                        count(Severity::Warning),
                        ui.visuals().warn_fg_color,
                    ),
                    (
                        crate::icons::INFO,
                        Severity::Info,
                        count(Severity::Info),
                        weak,
                    ),
                ];
                for (icon, severity, number, color) in counts {
                    // Con cero no hay nada que avisar: el icono se apaga.
                    let color = if number == 0 { weak } else { color };
                    ui.label(RichText::new(format!("{icon} {number}")).color(color))
                        .on_hover_text(count_label(severity, number));
                }
            });
            if !open {
                return;
            }
            egui::ScrollArea::vertical().show(ui, |ui| {
                if from_file.is_none() {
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
                        RichText::new(format!("{}  {}", diagnostic.code, diagnostic.message))
                            .color(color),
                    );
                    if let Some(hint) = &diagnostic.hint {
                        ui.label(RichText::new(format!("    → {hint}")).small().weak());
                    }
                }
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_label_uses_the_right_plural() {
        assert_eq!(count_label(Severity::Error, 1), "1 error");
        assert_eq!(count_label(Severity::Error, 0), "0 errores");
        assert_eq!(count_label(Severity::Warning, 2), "2 avisos");
        assert_eq!(count_label(Severity::Info, 1), "1 informativo");
        assert_eq!(count_label(Severity::Info, 4), "4 informativos");
    }
}
