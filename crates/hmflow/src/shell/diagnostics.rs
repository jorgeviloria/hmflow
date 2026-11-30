//! Lista completa de diagnósticos, con filtro por severidad.

use eframe::egui;
use egui::{Color32, Margin, RichText, Stroke, vec2};

use crate::app::App;
use crate::kit::{tokens, widgets};
use crate::state::DiagnosticFilter;

pub(crate) fn show(app: &mut App, ctx: &egui::Context) {
    if !app.state.diagnostics_open {
        return;
    }
    let t = tokens::of(ctx);
    let Some(workspace) = &app.state.project else {
        app.state.diagnostics_open = false;
        return;
    };
    let total = workspace.diagnostics.len();
    let warnings = workspace
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.severity == hm_core::Severity::Warning)
        .count();
    let errors = workspace
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.is_error())
        .count();
    let visible: Vec<hm_core::Diagnostic> = app
        .state
        .filtered_diagnostics()
        .into_iter()
        .cloned()
        .collect();
    let mut close = false;
    let mut copy = false;
    let mut filter = app.state.diagnostic_filter;

    let frame = egui::Frame::new()
        .fill(t.panel)
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(12.0)
        .inner_margin(Margin::same(18))
        .shadow(egui::epaint::Shadow {
            offset: [0, 18],
            blur: 42,
            spread: 0,
            color: Color32::from_black_alpha(150),
        });
    egui::Modal::new(egui::Id::unique("hmflow_diagnostics_modal"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(700.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Diagnósticos")
                            .size(20.0)
                            .family(egui::FontFamily::Name(std::sync::Arc::from(
                                "InterSemiBold",
                            )))
                            .color(t.text),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{total} diagnósticos del proyecto y del cálculo · {errors} error{}",
                            if errors == 1 { "" } else { "es" }
                        ))
                        .size(10.0)
                        .color(t.text_weak),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::icon_button(ui, egui_phosphor::regular::X, "Cerrar").clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                for (candidate, label, count) in [
                    (DiagnosticFilter::All, "Todos", total),
                    (DiagnosticFilter::Warnings, "Avisos", warnings),
                    (DiagnosticFilter::Errors, "Errores", errors),
                ] {
                    let selected = filter == candidate;
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(format!("{label} · {count}"))
                                    .size(10.0)
                                    .color(if selected { Color32::WHITE } else { t.text }),
                            )
                            .fill(if selected { t.accent } else { t.panel_alt })
                            .stroke(Stroke::new(1.0, t.border))
                            .corner_radius(6.0)
                            .min_size(vec2(104.0, 26.0)),
                        )
                        .clicked()
                    {
                        filter = candidate;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Copiar").size(10.0).color(t.text))
                                .fill(t.panel_alt)
                                .stroke(Stroke::new(1.0, t.border))
                                .corner_radius(6.0)
                                .min_size(vec2(84.0, 26.0)),
                        )
                        .clicked()
                    {
                        copy = true;
                    }
                });
            });
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);
            if visible.is_empty() {
                ui.label(
                    RichText::new("No hay diagnósticos con ese filtro.")
                        .size(10.5)
                        .color(t.text_weak),
                );
            } else {
                egui::ScrollArea::vertical()
                    .id_salt("hmflow_diagnostics_scroll")
                    .max_height(400.0)
                    .show(ui, |ui| {
                        for diagnostic in &visible {
                            row(ui, diagnostic, t);
                        }
                    });
            }
        });

    if close {
        app.state.diagnostics_open = false;
    } else if filter != app.state.diagnostic_filter {
        app.state.diagnostic_filter = filter;
    } else if copy {
        let mut text = String::new();
        for diagnostic in &visible {
            text.push_str(&format!(
                "{} · {} · {}",
                diagnostic.code,
                diagnostic.message,
                severity_label(diagnostic.severity)
            ));
            if let Some(hint) = &diagnostic.hint {
                text.push_str(" · ");
                text.push_str(hint);
            }
            text.push('\n');
        }
        ctx.copy_text(text);
        app.state.say("Diagnósticos copiados al portapapeles.");
    }
}

fn row(ui: &mut egui::Ui, diagnostic: &hm_core::Diagnostic, t: &tokens::Tokens) {
    let color = severity_color(diagnostic.severity, t);
    egui::Frame::new()
        .fill(t.panel_alt)
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(6.0)
        .inner_margin(Margin::symmetric(9, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("●").size(9.0).color(color));
                ui.label(
                    RichText::new(&diagnostic.code)
                        .size(9.5)
                        .strong()
                        .color(color),
                );
                ui.label(
                    RichText::new(area(&diagnostic.code))
                        .size(8.5)
                        .color(t.text_weak),
                );
                ui.label(
                    RichText::new(severity_label(diagnostic.severity))
                        .size(8.5)
                        .color(t.text_weak),
                );
            });
            ui.label(RichText::new(&diagnostic.message).size(10.5).color(t.text));
            if let Some(hint) = &diagnostic.hint {
                ui.label(RichText::new(hint).size(9.0).color(t.text_weak));
            }
        });
    ui.add_space(4.0);
}

fn severity_color(severity: hm_core::Severity, t: &tokens::Tokens) -> Color32 {
    match severity {
        hm_core::Severity::Info => t.text_weak,
        hm_core::Severity::Warning => t.warn,
        hm_core::Severity::Error | hm_core::Severity::Blocking => t.error,
    }
}

fn severity_label(severity: hm_core::Severity) -> &'static str {
    match severity {
        hm_core::Severity::Info => "info",
        hm_core::Severity::Warning => "aviso",
        hm_core::Severity::Error => "error",
        hm_core::Severity::Blocking => "bloqueo",
    }
}

fn area(code: &str) -> &'static str {
    if code.starts_with("HM-PROJ") {
        "proyecto"
    } else if code.starts_with("HM-GEO") {
        "meridiano"
    } else if code.starts_with("HM-MEC") {
        "mecánica"
    } else if code.starts_with("HM-NPSH") || code.starts_with("HM-VIS") {
        "fluido"
    } else if code.starts_with("HM-DES") {
        "diseño"
    } else {
        "motor"
    }
}
