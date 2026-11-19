//! Historial inferior: transporte y journal.

use eframe::egui;
use egui::RichText;
use egui_phosphor::regular;

use crate::app::App;
use crate::kit::{tokens, widgets};

pub(crate) fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = tokens::of(ui.ctx());
    egui::Panel::bottom("hmflow_history")
        .exact_size(40.0)
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(t.panel)
                .stroke(egui::Stroke::new(1.0, t.border))
                .inner_margin(egui::Margin::symmetric(10, 4)),
        )
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(
                    RichText::new("History")
                        .size(9.5)
                        .strong()
                        .color(t.text_weak),
                );
                if widgets::icon_button(ui, regular::SKIP_BACK, "Primero").clicked() {
                    app.state.say("History · Fase 2");
                }
                if widgets::icon_button(ui, regular::CARET_LEFT, "Anterior").clicked() {
                    app.state.say("History · Fase 2");
                }
                if widgets::icon_button(ui, regular::CARET_RIGHT, "Siguiente").clicked() {
                    app.state.say("History · Fase 2");
                }
                if widgets::icon_button(ui, regular::SKIP_FORWARD, "Último").clicked() {
                    app.state.say("History · Fase 2");
                }
                ui.separator();
                ui.label(
                    RichText::new("Sin comandos todavía")
                        .size(9.0)
                        .color(t.text_weak),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new("0 comandos").size(8.5).color(t.text_weak));
                });
            });
        });
}
