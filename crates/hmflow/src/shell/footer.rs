//! Barra de estado minimalista con alertas, errores y estado del diseño.

use eframe::egui;
use egui::{Color32, RichText, vec2};
use hm_core::Severity;

use crate::app::App;
use crate::kit::tokens;

pub(crate) fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = tokens::of(ui.ctx());
    let (diag_errors, diag_warnings, first_alert) = diagnostic_summary(app);

    let (dot_color, text, text_color, clickable_diag) = if let Some(err) = &app.state.error {
        (t.error, err.title.clone(), t.error, true)
    } else if let Some(msg) = app.state.blade_errors.first() {
        (t.error, msg.clone(), t.error, false)
    } else if diag_errors > 0 {
        let label = if let Some(first) = &first_alert {
            format!("{diag_errors} error(es) · {first}")
        } else {
            format!("{diag_errors} error(es)")
        };
        (t.error, label, t.error, true)
    } else if diag_warnings > 0 {
        let label = if diag_warnings == 1 {
            if let Some(first) = &first_alert {
                format!("1 aviso · {first}")
            } else {
                "1 aviso".to_string()
            }
        } else {
            format!("{diag_warnings} avisos hidráulicos")
        };
        (Color32::from_rgb(230, 168, 60), label, t.text_weak, true)
    } else if let Some(status) = &app.state.status {
        (t.ok, status.clone(), t.text_weak, false)
    } else {
        (t.ok, "Sin alertas".to_string(), t.text_weak, true)
    };

    egui::Panel::bottom("hmflow_footer")
        .exact_size(24.0)
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(t.panel_alt)
                .stroke(egui::Stroke::new(1.0, t.border))
                .inner_margin(egui::Margin::symmetric(10, 2)),
        )
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                let (dot_rect, _) = ui.allocate_exact_size(vec2(8.0, 8.0), egui::Sense::hover());
                ui.painter()
                    .circle_filled(dot_rect.center(), 3.5, dot_color);
                ui.add_space(2.0);

                let status_btn =
                    egui::Button::new(RichText::new(&text).size(10.0).color(text_color))
                        .frame(false);
                let resp = ui.add(status_btn);
                if clickable_diag && resp.on_hover_text("Abrir panel de diagnósticos").clicked() {
                    app.command("Diagnósticos");
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    if ui
                        .add(
                            egui::Button::new(RichText::new("⌘K").size(9.5).color(t.text_weak))
                                .frame(false),
                        )
                        .on_hover_text("Buscar comandos (⌘K)")
                        .clicked()
                    {
                        app.command("Buscar");
                    }
                    if app.state.sketch_open {
                        let scale = format!("{:.1} px/mm", app.state.sketch_zoom);
                        let coordinates =
                            app.state.sketch_cursor.map_or(scale.clone(), |[z, r]| {
                                format!("z {z:.1} · r {r:.1} mm   |   {scale}")
                            });
                        ui.label(RichText::new(coordinates).size(10.0).color(t.text_weak));
                    } else if !app.state.last_action.is_empty() {
                        ui.label(
                            RichText::new(&app.state.last_action)
                                .size(9.5)
                                .color(t.text_weak),
                        );
                    }
                });
            });
        });
}

fn diagnostic_summary(app: &App) -> (usize, usize, Option<String>) {
    let Some(workspace) = &app.state.project else {
        return (0, 0, None);
    };
    let mut errors = 0usize;
    let mut warnings = 0usize;
    let mut first_msg = None;
    for diag in &workspace.analysis.diagnostics {
        match diag.severity {
            Severity::Error | Severity::Blocking => {
                errors += 1;
                if first_msg.is_none() {
                    first_msg = Some(diag.message.clone());
                }
            }
            Severity::Warning => {
                warnings += 1;
                if first_msg.is_none() {
                    first_msg = Some(diag.message.clone());
                }
            }
            Severity::Info => {}
        }
    }
    (errors, warnings, first_msg)
}
