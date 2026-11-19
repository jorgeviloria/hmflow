//! Línea de comandos y estado.

use eframe::egui;
use egui::{FontId, RichText};

use crate::app::App;
use crate::kit::tokens;

pub(crate) fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = tokens::of(ui.ctx());
    egui::Panel::bottom("hmflow_footer")
        .exact_size(32.0)
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(t.panel_alt)
                .stroke(egui::Stroke::new(1.0, t.border))
                .inner_margin(egui::Margin::symmetric(10, 3)),
        )
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(RichText::new(">").monospace().size(11.0).color(t.text_weak));
                let response = ui.add(
                    egui::TextEdit::singleline(&mut app.state.command)
                        .hint_text("Escribe un comando… (S para buscar)")
                        .desired_width(420.0)
                        .font(FontId::proportional(10.0)),
                );
                if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                    let command = app.state.command.trim().to_string();
                    if !command.is_empty() {
                        app.state.say(format!("{command} · Fase 2"));
                    }
                    app.state.command.clear();
                }
                ui.separator();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(
                            app.state
                                .status
                                .clone()
                                .unwrap_or_else(|| "Sin proyecto · 0 fórmulas · SI".to_string()),
                        )
                        .size(9.0)
                        .color(t.text_weak),
                    );
                });
            });
        });
}
