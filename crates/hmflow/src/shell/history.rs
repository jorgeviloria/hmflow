//! Historial inferior: transporte y journal.

use eframe::egui;
use egui::RichText;
use egui_phosphor::regular;

use crate::app::App;
use crate::kit::{tokens, widgets};

fn history_kind(app: &App) -> &'static str {
    match app.state.project.as_ref() {
        Some(project)
            if project.point.blade_count.is_some() || project.point.beta2_deg.is_some() =>
        {
            "Rodete"
        }
        Some(_) => "Punto",
        None => "Punto",
    }
}

pub(crate) fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = tokens::of(ui.ctx());
    egui::Panel::bottom("hmflow_history")
        .exact_size(44.0)
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(t.panel)
                .stroke(egui::Stroke::new(1.0, t.border))
                .inner_margin(egui::Margin::symmetric(10, 4)),
        )
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(RichText::new("History").size(11.0).strong().color(t.text));
                if widgets::icon_button(ui, regular::SKIP_BACK, "Primero").clicked() {
                    while app.state.journal.can_undo() {
                        app.undo();
                    }
                }
                if widgets::icon_button(ui, regular::CARET_LEFT, "Anterior").clicked() {
                    app.undo();
                }
                if widgets::icon_button(ui, regular::CARET_RIGHT, "Siguiente").clicked() {
                    app.redo();
                }
                if widgets::icon_button(ui, regular::SKIP_FORWARD, "Último").clicked() {
                    while app.state.journal.can_redo() {
                        app.redo();
                    }
                }
                ui.separator();
                if app.state.journal.len() == 0 {
                    ui.label(
                        RichText::new("Cada comando que cambia el modelo aparece aquí.")
                            .size(9.5)
                            .color(t.text_weak),
                    );
                } else {
                    egui::Frame::new()
                        .fill(t.accent.gamma_multiply(0.16))
                        .stroke(egui::Stroke::new(1.0, t.accent.gamma_multiply(0.45)))
                        .corner_radius(4.0)
                        .inner_margin(egui::Margin::symmetric(7, 2))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{} ×{}",
                                    history_kind(app),
                                    app.state.journal.position() + 1
                                ))
                                .size(9.0)
                                .color(t.accent),
                            );
                        });
                    ui.label(
                        RichText::new("Diseño recalculado y malla actualizada.")
                            .size(9.0)
                            .color(t.text_weak),
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(if app.state.journal.len() == 1 {
                            "1 comando".to_string()
                        } else {
                            format!("{} comandos", app.state.journal.len())
                        })
                        .size(8.5)
                        .color(t.text_weak),
                    );
                });
            });
        });
}
