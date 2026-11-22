//! Informe del diseño: vista previa y exportación JSON.

use eframe::egui;
use egui::{Color32, Margin, RichText, Stroke, vec2};

use crate::app::App;
use crate::kit::{tokens, widgets};

pub(crate) fn show(app: &mut App, ctx: &egui::Context) {
    if !app.state.report_open {
        return;
    }
    let t = tokens::of(ctx);
    let Some(workspace) = &app.state.project else {
        app.state.report_open = false;
        return;
    };
    let result = &workspace.analysis.result;
    let diagnostics = workspace.diagnostics.len();
    let json = app.state.report_json.clone().unwrap_or_default();
    let points = app.state.report_points;
    let mut close = false;
    let mut copy = false;
    let mut export = false;
    let mut chosen_points = points;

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
    egui::Modal::new(egui::Id::unique("hmflow_report_modal"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(760.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Informe")
                            .size(20.0)
                            .family(egui::FontFamily::Name(std::sync::Arc::from(
                                "InterSemiBold",
                            )))
                            .color(t.text),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{} · {} puntos de curva · {diagnostics} diagnósticos",
                            hm_engine::REPORT_FORMAT,
                            points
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
                metric(ui, "D2", &format!("{:.0} mm", result.d2.si * 1000.0));
                metric(ui, "η", &format!("{:.1} %", result.eta * 100.0));
                metric(ui, "NPSHr", &format!("{:.2} m", result.npshr_design.si));
                metric(
                    ui,
                    "P eje",
                    &format!("{:.1} kW", result.p_shaft.si / 1000.0),
                );
                metric(ui, "Avisos", &diagnostics.to_string());
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Puntos de curva")
                        .size(10.0)
                        .color(t.text_weak),
                );
                for candidate in [11usize, 21, 51] {
                    let selected = chosen_points == candidate;
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(candidate.to_string())
                                    .size(10.0)
                                    .color(if selected { Color32::WHITE } else { t.text }),
                            )
                            .fill(if selected { t.accent } else { t.panel_alt })
                            .stroke(Stroke::new(1.0, t.border))
                            .corner_radius(5.0)
                            .min_size(vec2(48.0, 24.0)),
                        )
                        .clicked()
                    {
                        chosen_points = candidate;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Exportar JSON…")
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(t.accent)
                            .corner_radius(6.0)
                            .min_size(vec2(136.0, 28.0)),
                        )
                        .clicked()
                    {
                        export = true;
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Copiar JSON").size(10.0).color(t.text),
                            )
                            .fill(t.panel_alt)
                            .stroke(Stroke::new(1.0, t.border))
                            .corner_radius(6.0)
                            .min_size(vec2(104.0, 28.0)),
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
            ui.label(
                RichText::new(format!(
                    "{} · {} líneas · {} KB",
                    hm_engine::METHOD,
                    json.lines().count(),
                    json.len() / 1024
                ))
                .size(9.0)
                .color(t.text_weak),
            );
            ui.add_space(4.0);
            egui::CollapsingHeader::new(RichText::new("Ver JSON").size(10.0).color(t.text))
                .id_salt("hmflow_report_json")
                .show(ui, |ui| {
                    egui::ScrollArea::both()
                        .id_salt("hmflow_report_scroll")
                        .max_height(300.0)
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(&json)
                                    .monospace()
                                    .size(8.5)
                                    .color(t.text_weak),
                            );
                        });
                });
        });

    if close {
        app.state.report_open = false;
    } else if chosen_points != points {
        app.state.set_report_points(chosen_points);
    } else if copy {
        ctx.copy_text(json);
        app.state.say("Informe copiado al portapapeles.");
    } else if export {
        app.state.export_report();
    }
}

fn metric(ui: &mut egui::Ui, label: &str, value: &str) {
    let t = tokens::of(ui.ctx());
    egui::Frame::new()
        .fill(t.panel_alt)
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(6.0)
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(label).size(8.0).color(t.text_weak));
                ui.label(
                    RichText::new(value)
                        .size(12.0)
                        .family(egui::FontFamily::Name(std::sync::Arc::from(
                            "InterSemiBold",
                        )))
                        .color(t.text),
                );
            });
        });
}
